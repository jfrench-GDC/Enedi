//! The fields of a step that happens on a board.
use super::*;
use enedi_core::boards::play;

const DOES: &[(&str, &str)] = &[
    ("move", "The player moves a piece"),
    ("put", "A piece is put on the board"),
    ("take", "Pieces are taken off the board"),
    ("become", "A piece turns into another kind"),
    ("push", "A piece is pushed or pulled"),
    ("jump", "A piece jumps over another"),
    ("crossing", "A crossing opens or closes"),
];
const OPENS: &[(&str, &str)] = &[
    ("open", "It opens"),
    ("close", "It closes"),
    ("switch", "It opens if shut, and shuts if open"),
];
const WHOSE: &[(&str, &str)] = &[
    ("own", "The player's own"),
    ("others", "Another player's"),
    ("anyone", "Anybody's"),
    ("table", "One that everyone shares"),
];
/// How near a piece or a place has to be to another piece.
const NEAR: &[(&str, &str)] = &[
    ("", "At any distance"),
    ("here", "On the same place as the piece that moved"),
    ("moved", "Near the piece that moved"),
];
const FAR: &[(&str, &str)] = &[
    ("any", "As far as it can pay for"),
    ("points", "Up to this much movement"),
    ("spaces", "Up to this many places"),
    ("exact", "Exactly this many places"),
];

/// A step that fits this book's first board.
pub(super) fn fresh(doc: &serde_json::Map<String, Value>, name: &str) -> Value {
    let board = doc.get("boards").map_or(&Value::Null, |rows| &rows[0]);
    let first = |row: &Value| row["id"].as_str().unwrap_or("").to_owned();
    json!({"op": "board", "do": "move", "board": first(board), "as": name,
        "piece": first(&board["pieces"][0]), "points": literal("number", 2)})
}

/// What a move leaves for later steps, and what an author calls each.
pub(super) fn bind(step: &Value, known: &mut Bindings) {
    let Some(name) = name_of(step).filter(|name| !name.is_empty()) else {
        return;
    };
    let called = pretty(name);
    for &(part, kind) in play::gives(step) {
        let label = match part {
            "" if matches!(through(step, "do"), "take" | "become") => {
                format!("{called}: there was a piece")
            }
            ".count" => format!("{called}: how many pieces"),
            ".hit" => format!("{called}: something stopped it"),
            "" if step["do"] == "crossing" => format!("{called}: it is open now"),
            "" => format!("{called}: it moved"),
            ".spent" => format!("{called}: movement used"),
            ".spaces" => format!("{called}: places crossed"),
            // Nothing an author can pick compares two places yet.
            _ => continue,
        };
        let binding = Binding {
            label,
            kind,
            capture: None,
        };
        known.insert(format!("{name}{part}"), binding);
    }
    if step["do"] != "crossing" {
        // Later steps can change something for the characters whose pieces these were.
        known.entry(name.to_owned()).or_insert(Binding {
            label: called,
            kind: "boolean",
            capture: None,
        });
    }
}

fn listed(rows: &[&Value]) -> Vec<(String, String)> {
    let rows = rows.iter().flat_map(|rows| rows.as_array()).flatten();
    rows.filter_map(|row| {
        let id = row["id"].as_str()?;
        let name = row["name"].as_str().filter(|name| !name.is_empty());
        Some((id.to_owned(), name.unwrap_or(id).to_owned()))
    })
    .collect()
}

impl Editor<'_> {
    pub(super) fn on_board(&self, site: &Site, step: &Value, known: &Bindings) -> El {
        let none = Value::Null;
        let boards = self.doc.get("boards").unwrap_or(&none);
        if boards.as_array().is_none_or(Vec::is_empty) {
            return shell::prose(
                self.k,
                "Draw a board on the Play tab, under Boards, then choose it here.",
            );
        }
        let pick = |key: &'static str, label: &str, options: &[(String, String)]| {
            let place = site.clone();
            chooser(
                self.s,
                self.k,
                &site.key(key),
                label,
                options,
                through(step, key),
                move |s, id| place.put(s, key, json!(id)),
            )
        };
        let board = rows_of_board(boards, through(step, "board"));
        let all = listed(&[boards]);
        let mut panel = column();
        if all.len() > 1 || board.is_null() {
            panel = panel.child(pick("board", "Which board", &all));
        }
        let place = site.clone();
        let (piece, edge) = (
            listed(&[&board["pieces"]]).into_iter().next(),
            crossings(board).into_iter().next(),
        );
        panel = panel.child(chooser(
            self.s,
            self.k,
            &site.key("do"),
            "What happens",
            &choices(DOES),
            through(step, "do"),
            move |s, does| {
                place.edit(s, |step| {
                    let board = step["board"].clone();
                    let name = step["as"].clone();
                    let first = |row: &Option<(String, String)>| {
                        json!(row.as_ref().map_or("", |(id, _)| id.as_str()))
                    };
                    *step = match does {
                        "move" => json!({"op": "board", "do": does, "board": board,
                            "piece": first(&piece), "points": literal("number", 2)}),
                        "put" | "take" | "jump" => json!({"op": "board", "do": does,
                            "board": board, "piece": first(&piece), "whose": "own"}),
                        "become" => json!({"op": "board", "do": does, "board": board,
                            "piece": first(&piece), "whose": "own", "into": first(&piece)}),
                        "push" => json!({"op": "board", "do": does, "board": board,
                            "piece": first(&piece), "whose": "others",
                            "spaces": literal("number", 1),
                            "from": {"near": {"of": first(&piece), "least": 1, "most": 1}}}),
                        _ => json!({"op": "board", "do": does, "board": board,
                            "crossing": first(&edge), "open": "switch"}),
                    };
                    if name.is_string() {
                        step["as"] = name;
                    }
                })
            },
        ));
        if step["do"] == "crossing" {
            let crossings = crossings(board);
            if crossings.is_empty() {
                return panel.child(shell::prose(
                    self.k,
                    "On the Boards page, press a place and change one of its crossings first.",
                ));
            }
            return panel
                .child(pick("crossing", "Which crossing", &crossings))
                .child(pick("open", "What it does", &choices(OPENS)));
        }
        let pieces = listed(&[&board["pieces"]]);
        if step["do"] != "move" {
            return panel.child(self.pieces_step(site, step, board, &pieces, known));
        }
        panel = panel.child(pick("piece", "Which piece", &pieces));
        let far = match (step["points"].is_null(), step["spaces"].is_null()) {
            (false, _) => "points",
            (_, false) if step["exact"] == true => "exact",
            (_, false) => "spaces",
            _ => "any",
        };
        let place = site.clone();
        let held = [&step["points"], &step["spaces"]].into_iter();
        let held = held.clone().find(|node| !node.is_null()).cloned();
        panel = panel.child(chooser(
            self.s,
            self.k,
            &site.key("far"),
            "How far",
            &choices(FAR),
            far,
            move |s, far| {
                let held = held.clone().unwrap_or_else(|| literal("number", 2));
                place.edit(s, |step| {
                    let Some(row) = step.as_object_mut() else {
                        return;
                    };
                    for key in ["points", "spaces", "exact"] {
                        row.remove(key);
                    }
                    match far {
                        "points" => drop(row.insert("points".into(), held)),
                        "any" => {}
                        _ => drop(row.insert("spaces".into(), held)),
                    }
                    if far == "exact" {
                        row.insert("exact".into(), json!(true));
                    }
                })
            },
        ));
        for key in ["points", "spaces"] {
            if !step[key].is_null() {
                panel = panel
                    .child(self.expression(site, key, "How many", &step[key], known, "number", 2));
            }
        }
        let (place, stay) = (site.clone(), step["optional"] == true);
        panel.child(pickers::switch(
            self.k,
            "The player may leave it where it is",
            &site.key("optional"),
            stay,
            move |s| place.put(s, "optional", if stay { Value::Null } else { json!(true) }),
        ))
    }
}

/// Every crossing that an author can change, with the words players see.
fn crossings(board: &Value) -> Vec<(String, String)> {
    let Ok(board) = serde_json::from_value::<enedi_core::boards::Board>(board.clone()) else {
        return vec![];
    };
    let links = board.crossings();
    let named = links
        .iter()
        .map(|link| (link.id.clone(), play::crossing_name(&board, link)));
    named.collect()
}

/// The places with a name or a mark, and every mark there is.
fn places(board: &Value) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut marks = std::collections::BTreeSet::new();
    let model = serde_json::from_value::<enedi_core::boards::Board>(board.clone()).ok();
    for layout in board["layouts"].as_array().into_iter().flatten() {
        for spot in layout["spots"].as_array().into_iter().flatten() {
            let tags = spot["tags"].as_array().into_iter().flatten();
            marks.extend(tags.filter_map(Value::as_str));
            if spot["gone"] != true {
                let place = format!("{}/{}", through(layout, "id"), through(spot, "id"));
                let name = model.as_ref().map(|board| play::place_name(board, &place));
                found.push((format!("at:{place}"), name.unwrap_or(place)));
            }
        }
    }
    let marked = marks
        .iter()
        .map(|mark| (format!("tag:{mark}"), format!("A place marked {mark}")));
    let regions = listed(&[&board["regions"]]).into_iter();
    let regions = regions.map(|(id, name)| (format!("region:{id}"), format!("In {name}")));
    marked.chain(regions).chain(found).collect()
}

impl Editor<'_> {
    /// The steps that put, take, change, push or jump, which all name pieces alike.
    fn pieces_step(
        &self,
        site: &Site,
        step: &Value,
        board: &Value,
        pieces: &[(String, String)],
        known: &Bindings,
    ) -> El {
        let does = through(step, "do").to_owned();
        let pick = |key: &'static str, label: &str, options: &[(String, String)], now: &str| {
            let place = site.clone();
            chooser(
                self.s,
                self.k,
                &site.key(key),
                label,
                options,
                now,
                move |s, id| {
                    let value = match id {
                        "" => Value::Null,
                        id => json!(id),
                    };
                    place.put(s, key, value)
                },
            )
        };
        let flag = |key: &'static str, label: &str| {
            let (place, on) = (site.clone(), step[key] == true);
            pickers::switch(self.k, label, &site.key(key), on, move |s| {
                place.put(s, key, if on { Value::Null } else { json!(true) })
            })
        };
        let mut panel = column().child(self.which_pieces(site, step, pieces, does != "put"));
        match does.as_str() {
            "put" => panel = panel.child(self.where_is(site, step, "to", "Where to", board, known)),
            "jump" => {
                let now = step["over"].as_str().unwrap_or("anyone");
                panel = panel
                    .child(pick("over", "Over whose piece", &choices(WHOSE), now))
                    .child(flag(
                        "capture",
                        "Take the piece it jumps over off the board",
                    ));
            }
            _ => {
                panel =
                    panel.child(self.where_is(site, step, "from", "Where it is now", board, known))
            }
        }
        match does.as_str() {
            "become" => {
                let now = through(step, "into");
                panel = panel.child(pick("into", "What it turns into", pieces, now));
            }
            "push" => {
                let node = &step["spaces"];
                panel = panel
                    .child(self.expression(
                        site,
                        "spaces",
                        "How many places",
                        node,
                        known,
                        "number",
                        1,
                    ))
                    .child(flag("toward", "Pull it nearer instead"));
            }
            _ => {}
        }
        if matches!(does.as_str(), "take" | "become") {
            panel = panel.child(flag("all", "All of them at once, without asking"));
        }
        panel.child(flag("optional", "The player may say no"))
    }

    /// Which kind of piece, and whose.
    fn which_pieces(
        &self,
        site: &Site,
        node: &Value,
        pieces: &[(String, String)],
        any: bool,
    ) -> El {
        let mut kinds = match any {
            true => choices(&[("", "Any kind")]),
            false => vec![],
        };
        kinds.extend(pieces.iter().cloned());
        let mut panel = column();
        for (key, label, options) in [
            ("piece", "Which piece", kinds),
            ("whose", "Whose piece", choices(WHOSE)),
        ] {
            let now = match through(node, key) {
                "" if key == "whose" => "own",
                now => now,
            };
            let place = site.clone();
            panel = panel.child(chooser(
                self.s,
                self.k,
                &site.key(key),
                label,
                &options,
                now,
                move |s, id| {
                    let value = match id {
                        "" => Value::Null,
                        id => json!(id),
                    };
                    place.put(s, key, value)
                },
            ));
        }
        panel
    }

    /// Where a piece is or goes: on which places, and how near to another piece.
    fn where_is(
        &self,
        site: &Site,
        node: &Value,
        key: &'static str,
        label: &str,
        board: &Value,
        known: &Bindings,
    ) -> El {
        let (held, here) = (&node[key], site.child(key));
        let mut options = choices(&[("", "Anywhere on the board")]);
        if key != "to" {
            options.extend(choices(&[("off", "Off the board")]));
        }
        options.extend(places(board));
        let now = match ["at", "tag", "region"]
            .iter()
            .find(|part| held[**part].is_string())
        {
            Some(part) => format!("{part}:{}", through(held, part)),
            None if held["off"] == true => "off".into(),
            None => String::new(),
        };
        let place = site.clone();
        // Saves with no `where` at all when nothing is left to say.
        let change = move |s: &mut Studio, edit: &dyn Fn(&mut serde_json::Map<String, Value>)| {
            place.edit(s, |node| {
                let mut row = node[key].as_object().cloned().unwrap_or_default();
                edit(&mut row);
                match row.is_empty() {
                    true => drop(node.as_object_mut().map(|node| node.remove(key))),
                    false => node[key] = Value::Object(row),
                }
            })
        };
        let set = change.clone();
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &here.key("place"),
            label,
            &options,
            &now,
            move |s, id| {
                set(s, &|row| {
                    for part in ["at", "tag", "region", "off"] {
                        row.remove(part);
                    }
                    if id == "off" {
                        // Off the board there is no near or far.
                        *row = serde_json::Map::from_iter([("off".to_owned(), json!(true))]);
                    } else if let Some((part, id)) = id.split_once(':') {
                        row.insert(part.to_owned(), json!(id));
                    }
                })
            },
        ));
        if held["off"] == true {
            return panel;
        }
        let near = &held["near"];
        let mut options = choices(NEAR);
        for (id, name) in listed(&[&board["pieces"]]) {
            options.push((format!("of:{id}"), format!("Near the player's own {name}")));
        }
        let here_now = near["of"].is_null() && near["most"] == 0;
        let now = match near["of"].as_str() {
            _ if !near.is_object() => String::new(),
            Some(of) => format!("of:{of}"),
            None if here_now => "here".into(),
            None => "moved".into(),
        };
        let set = change.clone();
        panel = panel.child(chooser(
            self.s,
            self.k,
            &here.key("near"),
            "How near",
            &options,
            &now,
            move |s, id| {
                set(s, &|row| {
                    let mut near = json!({"least": 1, "most": 1});
                    match id {
                        "" => return drop(row.remove("near")),
                        "here" => near = json!({"most": 0}),
                        id => {
                            if let Some((_, of)) = id.split_once(':') {
                                near["of"] = json!(of);
                            }
                        }
                    }
                    row.insert("near".into(), near);
                })
            },
        ));
        if near.is_object() && !here_now {
            let at = here.child("near");
            for (part, label) in [
                ("least", "At least this many places away"),
                ("most", "At most this many places away"),
            ] {
                panel =
                    panel.child(self.expression(&at, part, label, &near[part], known, "number", 1));
            }
            for (part, label) in [
                ("sees", "Nothing may stand in the line between them"),
                ("through", "Count places through walls"),
            ] {
                let (set, on) = (change.clone(), near[part] == true);
                panel = panel.child(pickers::switch(
                    self.k,
                    label,
                    &at.key(part),
                    on,
                    move |s| {
                        set(s, &|row| {
                            if on {
                                row["near"].as_object_mut().map(|near| near.remove(part));
                            } else {
                                row["near"][part] = json!(true);
                            }
                        })
                    },
                ));
            }
        }
        if key == "to" {
            let on = held["empty"] == true;
            panel = panel.child(pickers::switch(
                self.k,
                "Only where nothing stands",
                &here.key("empty"),
                on,
                move |s| {
                    change(s, &|row| match on {
                        true => drop(row.remove("empty")),
                        false => drop(row.insert("empty".into(), json!(true))),
                    })
                },
            ));
        }
        panel
    }

    /// A number that counts pieces, for a rule that asks how many there are.
    pub(super) fn counts_pieces(&self, site: &Site, node: &Value, known: &Bindings) -> El {
        let (held, here) = (&node["pieces"], site.child("pieces"));
        let none = Value::Null;
        let boards = self.doc.get("boards").unwrap_or(&none);
        let board = rows_of_board(boards, through(held, "board"));
        let all = listed(&[boards]);
        let mut panel = column();
        if all.len() > 1 || board.is_null() {
            let place = here.clone();
            panel = panel.child(chooser(
                self.s,
                self.k,
                &here.key("board"),
                "Which board",
                &all,
                through(held, "board"),
                // Its pieces and places belong to the board that it counts on.
                move |s, id| place.edit(s, |node| *node = json!({"board": id})),
            ));
        }
        panel
            .child(self.which_pieces(&here, held, &listed(&[&board["pieces"]]), true))
            .child(self.where_is(&here, held, "where", "Where", board, known))
    }

    /// A count of pieces to begin with, when this book has a board.
    pub(super) fn first_pieces(&self) -> Option<Value> {
        let board = self.doc.get("boards")?.as_array()?.first()?;
        Some(json!({"pieces": {"board": through(board, "id"), "whose": "own"}}))
    }
}

fn rows_of_board<'a>(boards: &'a Value, id: &str) -> &'a Value {
    let mut rows = boards.as_array().into_iter().flatten();
    rows.find(|row| row["id"] == id).unwrap_or(&Value::Null)
}
