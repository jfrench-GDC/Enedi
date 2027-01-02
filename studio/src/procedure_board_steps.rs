//! The fields of a step that happens on a board.
use super::*;
use enedi_core::boards::{aim, pick, play, tiles, unseen};

#[path = "procedure_board_aims.rs"]
mod aims;

const DOES: &[(&str, &str)] = &[
    ("move", "The player moves a piece"),
    ("put", "A piece is put on the board"),
    ("take", "Pieces are taken off the board"),
    ("become", "A piece turns into another kind"),
    ("push", "A piece is pushed or pulled"),
    ("jump", "A piece jumps over another"),
    ("aim", "A piece is aimed at"),
    ("sweep", "Everything in an area is hit"),
    ("face", "A piece turns to face another way"),
    ("drive", "A piece goes a set way"),
    ("show", "Everyone is shown where a hidden piece is"),
    ("conceal", "A piece goes into hiding"),
    ("expose", "A piece comes out of hiding"),
    ("seek", "The player looks for hidden pieces"),
    ("crossing", "A crossing opens or closes"),
];
/// What can happen to a tile, on a board that has any.
const TILES: &[(&str, &str)] = &[
    ("lay", "A tile is laid"),
    ("turn", "A tile is turned where it lies"),
    ("shift", "A tile moves, with what stands on it"),
    ("lift", "A tile is taken away"),
    ("reveal", "A face-down tile is turned up"),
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
/// What a place may not share with a piece that the player already has there.
const ALONE: &[(&str, &str)] = &[
    ("", "It doesn't matter"),
    ("row", "Not in a row with one of the player's pieces"),
    ("column", "Not in a column with one of the player's pieces"),
    ("region", "Not in a region with one of the player's pieces"),
    ("next", "Not next to one of the player's pieces"),
];
const MEASURES: &[(&str, &str)] = &[
    ("pieces", "How many pieces"),
    ("places", "How many places they stand on"),
    ("group", "How many places their largest group covers"),
    ("groups", "How many separate groups they make"),
    ("line", "How long their longest straight line is"),
    ("regions", "How many regions they are in"),
    ("full", "What the regions they fill are worth"),
    ("enclosed", "How many empty places they shut in"),
    ("joins", "Whether they join two places, as 1 or 0"),
    ("route", "How many pieces their longest route has"),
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
            ".cover" => format!("{called}: the cover it has"),
            ".spaces" if step["do"] == "aim" => format!("{called}: how far away it is"),
            "" if step["do"] == "seek" => format!("{called}: something was found"),
            "" if unseen::DOES.contains(&through(step, "do")) => format!("{called}: it was done"),
            "" if aim::DOES.contains(&through(step, "do")) => format!("{called}: it was done"),
            ".touching" => format!("{called}: how many tiles it touches"),
            ".hit" => format!("{called}: something stopped it"),
            "" if step["do"] == "crossing" => format!("{called}: it is open now"),
            "" if tiles::DOES.contains(&through(step, "do")) => format!("{called}: it was done"),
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
        let tile_kinds = listed(&[&board["tiles"]]);
        let mut does = choices(DOES);
        if !tile_kinds.is_empty() {
            does.extend(choices(TILES));
        }
        let tile = tile_kinds.first().cloned();
        let (piece, edge) = (
            listed(&[&board["pieces"]]).into_iter().next(),
            crossings(board).into_iter().next(),
        );
        panel = panel.child(chooser(
            self.s,
            self.k,
            &site.key("do"),
            "What happens",
            &does,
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
                        "face" | "aim" | "sweep" | "drive" => {
                            aims::fresh(does, &board, &first(&piece))
                        }
                        "show" | "conceal" | "expose" => json!({"op": "board", "do": does,
                            "board": board, "piece": first(&piece), "whose": "own"}),
                        "seek" => json!({"op": "board", "do": does, "board": board,
                            "whose": "others"}),
                        "lay" => json!({"op": "board", "do": does, "board": board,
                            "tile": first(&tile), "beside": {}}),
                        "turn" | "shift" | "lift" | "reveal" => {
                            json!({"op": "board", "do": does, "board": board})
                        }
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
        if tiles::DOES.contains(&through(step, "do")) {
            return panel.child(self.tile_step(site, step, board, &tile_kinds, known));
        }
        let pieces = listed(&[&board["pieces"]]);
        if aim::DOES.contains(&through(step, "do")) {
            return panel.child(self.aim_step(site, step, board, &pieces, known));
        }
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
    for tile in board["tiles"].as_array().into_iter().flatten() {
        for spot in tile["spots"].as_array().into_iter().flatten() {
            let tags = spot["tags"].as_array().into_iter().flatten();
            marks.extend(tags.filter_map(Value::as_str));
        }
    }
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
    /// The steps that lay a tile or change one that lies there.
    fn tile_step(
        &self,
        site: &Site,
        step: &Value,
        board: &Value,
        kinds: &[(String, String)],
        known: &Bindings,
    ) -> El {
        let does = through(step, "do").to_owned();
        let flag = |key: &'static str, label: &str| {
            let (place, on) = (site.clone(), step[key] == true);
            pickers::switch(self.k, label, &site.key(key), on, move |s| {
                place.put(s, key, if on { Value::Null } else { json!(true) })
            })
        };
        let mut panel = column();
        let none = Value::Null;
        let piles = listed(&[self.doc.get("zones").unwrap_or(&none)]);
        let mut options: Vec<(String, String)> = match does.as_str() {
            "lay" => vec![],
            _ => choices(&[("", "Any tile")]),
        };
        options.extend(kinds.iter().cloned());
        let pile = through(&step["tile"], "ref").strip_prefix("zone.");
        if does == "lay" && !piles.is_empty() {
            options.extend(choices(&[("@pile", "The one on the last card of a pile")]));
        }
        // What lies face down is nobody's to know, so its kind can't be asked for.
        if does != "reveal" {
            let place = site.clone();
            let first = piles.first().map_or(String::new(), |(id, _)| id.clone());
            panel = panel.child(chooser(
                self.s,
                self.k,
                &site.key("tile"),
                "Which tile",
                &options,
                pile.map_or(through(step, "tile"), |_| "@pile"),
                move |s, id| {
                    let tile = match id {
                        "" => Value::Null,
                        "@pile" => json!({"ref": format!("zone.{first}")}),
                        id => json!(id),
                    };
                    place.put(s, "tile", tile)
                },
            ));
        }
        if let Some(pile) = pile {
            let place = site.clone();
            panel = panel
                .child(chooser(
                    self.s,
                    self.k,
                    &site.key("pile"),
                    "Which pile",
                    &piles,
                    pile,
                    move |s, id| place.put(s, "tile", json!({"ref": format!("zone.{id}")})),
                ))
                .child(shell::prose(
                    self.k,
                    "The card's id says which tile it is, so give both the same one.",
                ));
        }
        if matches!(does.as_str(), "turn" | "shift" | "lift") {
            panel = panel.child(self.where_is(site, step, "from", "Where it is now", board, known));
        }
        let (words, start) = match does.as_str() {
            "turn" => ("Turn it by a set amount", 1),
            "shift" => ("It can only go so far", 1),
            _ => ("", 0),
        };
        if start > 0 {
            let (place, on) = (site.clone(), !step["spaces"].is_null());
            panel = panel.child(pickers::switch(
                self.k,
                words,
                &site.key("far"),
                on,
                move |s| {
                    let to = if on {
                        Value::Null
                    } else {
                        literal("number", start)
                    };
                    place.put(s, "spaces", to)
                },
            ));
            if on {
                let label = match does.as_str() {
                    "turn" => "How many sides to the right",
                    _ => "At most this many places",
                };
                let node = &step["spaces"];
                panel =
                    panel.child(self.expression(site, "spaces", label, node, known, "number", 1));
            }
        }
        if does != "reveal" {
            let (place, on) = (site.clone(), step["beside"].is_object());
            let words = match does.as_str() {
                "lay" | "shift" => "It has to touch another tile there",
                _ => "Only a tile that touches another",
            };
            panel = panel.child(pickers::switch(
                self.k,
                words,
                &site.key("beside-on"),
                on,
                move |s| place.put(s, "beside", if on { Value::Null } else { json!({}) }),
            ));
            if on {
                let words = "The other tile has a place";
                panel = panel.child(self.where_is(site, step, "beside", words, board, known));
            }
        }
        if does == "lay" {
            panel = panel.child(flag("hidden", "It is laid face down"));
        }
        panel.child(flag("optional", "The player may say no"))
    }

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
        let mut panel = column().child(self.which_pieces(site, step, pieces, does != "put", false));
        match does.as_str() {
            "put" => panel = panel.child(self.where_is(site, step, "to", "Where to", board, known)),
            "seek" => {
                let words = "Where the player can look";
                panel = panel
                    .child(self.where_is(site, step, "to", words, board, known))
                    .child(flag(
                        "trail",
                        "Find tracks too, where it ever was while hidden",
                    ));
            }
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
        if does == "show" {
            let (place, on) = (site.clone(), !step["spaces"].is_null());
            panel = panel.child(pickers::switch(
                self.k,
                "Show the places it was before too",
                &site.key("far"),
                on,
                move |s| {
                    let n = if on {
                        Value::Null
                    } else {
                        literal("number", 1)
                    };
                    place.put(s, "spaces", n)
                },
            ));
            if on {
                let node = &step["spaces"];
                let words = "How many places back";
                panel =
                    panel.child(self.expression(site, "spaces", words, node, known, "number", 1));
            }
        }
        if matches!(
            does.as_str(),
            "take" | "become" | "show" | "conceal" | "expose"
        ) {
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
        each: bool,
    ) -> El {
        let mut kinds = match any {
            true => choices(&[("", "Any kind")]),
            false => vec![],
        };
        kinds.extend(pieces.iter().cloned());
        let mut whose = choices(WHOSE);
        if each || node["whose"] == pick::EACH {
            whose.extend(choices(&[(
                pick::EACH,
                "Each character's that is compared",
            )]));
        }
        let mut panel = column();
        for (key, label, options) in [
            ("piece", "Which piece", kinds),
            ("whose", "Whose piece", whose),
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
        // A tile always lies on the board.
        let of_tile = tiles::DOES.contains(&through(node, "do"));
        if key != "to" && !of_tile {
            options.extend(choices(&[("off", "Off the board")]));
        }
        if board["tiles"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty())
        {
            options.extend(choices(&[(
                "last",
                "On the tile that this action last laid",
            )]));
        }
        if self.swept() {
            options.extend(choices(&[(
                "area",
                "In the area that this action last hit",
            )]));
        }
        options.extend(places(board));
        options.extend(choices(&[("worked", "A place marked with a number")]));
        if board["regions"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty())
        {
            // A repeat looks at the regions one by one under a name of its own.
            let looked = known.iter().filter(|(_, row)| row.kind == "entity");
            options.extend(looked.map(|(id, row)| {
                (
                    format!("looked:{id}"),
                    format!("In the region of: {}", row.label),
                )
            }));
        }
        let now = match ["at", "tag", "region"]
            .iter()
            .find(|part| held[**part].is_string())
        {
            Some(part) => format!("{part}:{}", through(held, part)),
            None if held["tag"].is_object() => "worked".into(),
            None if held["region"].is_object() => {
                format!("looked:{}", through(&held["region"], "ref"))
            }
            None if held["off"] == true => "off".into(),
            None if held["tile"].is_string() => "last".into(),
            None if !held["area"].is_null() => "area".into(),
            None => String::new(),
        };
        let place = site.clone();
        // Saves with no `where` at all when nothing is left to say.
        let change = move |s: &mut Studio, edit: &dyn Fn(&mut serde_json::Map<String, Value>)| {
            place.edit(s, |node| {
                let mut row = node[key].as_object().cloned().unwrap_or_default();
                edit(&mut row);
                match row.is_empty() && key != "beside" {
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
                    for part in ["at", "tag", "region", "off", "tile", "area"] {
                        row.remove(part);
                    }
                    if id == "off" {
                        // Off the board there is no near or far.
                        *row = serde_json::Map::from_iter([("off".to_owned(), json!(true))]);
                    } else if id == "area" {
                        row.insert("area".into(), json!("last"));
                    } else if id == "last" {
                        row.insert("tile".into(), json!("last"));
                    } else if id == "worked" {
                        row.insert("tag".into(), literal("number", 1));
                    } else if let Some(id) = id.strip_prefix("looked:") {
                        row.insert("region".into(), json!({ "ref": id }));
                    } else if let Some((part, id)) = id.split_once(':') {
                        row.insert(part.to_owned(), json!(id));
                    }
                })
            },
        ));
        if held["off"] == true {
            return panel;
        }
        if held["tag"].is_object() {
            let words = "The mark is this number";
            let node = &held["tag"];
            panel = panel.child(self.expression(&here, "tag", words, node, known, "number", 1));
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
            let set = change.clone();
            panel = panel.child(self.sides_of(
                &at,
                board,
                near,
                key != "to" && !of_tile,
                move |s, part, value| {
                    set(s, &|row| {
                        let Some(near) = row["near"].as_object_mut() else {
                            return;
                        };
                        match value.is_null() {
                            true => drop(near.remove(part)),
                            false => drop(near.insert(part.to_owned(), value.clone())),
                        }
                    })
                },
            ));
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
            let set = change.clone();
            let now = through(&held["alone"], "within");
            panel = panel.child(chooser(
                self.s,
                self.k,
                &here.key("alone"),
                "Beside others",
                &choices(ALONE),
                now,
                move |s, id| {
                    set(s, &|row| match id {
                        "" => drop(row.remove("alone")),
                        id => drop(row.insert("alone".into(), json!({ "within": id }))),
                    })
                },
            ));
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
        // A rule that compares characters can count what each of them has.
        let each = known.contains_key(enedi_core::selection::ITEM);
        let pieces = listed(&[&board["pieces"]]);
        let now = match through(held, "measure") {
            "" => "pieces",
            now => now,
        };
        let place = here.clone();
        panel = panel
            .child(chooser(
                self.s,
                self.k,
                &here.key("measure"),
                "What to count",
                &choices(MEASURES),
                now,
                move |s, id| {
                    place.edit(s, |node| {
                        let Some(row) = node.as_object_mut() else {
                            return;
                        };
                        for key in ["measure", "slant", "first", "second", "through"] {
                            row.remove(key);
                        }
                        if id != "pieces" {
                            row.insert("measure".into(), json!(id));
                        }
                        if id == "joins" {
                            row.insert("first".into(), json!({}));
                            row.insert("second".into(), json!({}));
                        }
                    })
                },
            ))
            .child(self.which_pieces(&here, held, &pieces, true, each));
        panel = panel.child(self.where_is(&here, held, "where", "Where", board, known));
        if now == "line" {
            let (place, on) = (here.clone(), held["slant"] == true);
            panel = panel.child(pickers::switch(
                self.k,
                "A line may run from corner to corner",
                &here.key("slant"),
                on,
                move |s| place.put(s, "slant", if on { Value::Null } else { json!(true) }),
            ));
        }
        if now == "route" {
            let (place, on) = (here.clone(), held["through"].is_object());
            panel = panel.child(pickers::switch(
                self.k,
                "Places between them join a route, such as towns between roads",
                &here.key("through-on"),
                on,
                move |s| place.put(s, "through", if on { Value::Null } else { json!({}) }),
            ));
            if on {
                panel = panel.child(self.joined(&here, held, "through", "What joins them", board));
            }
        }
        if now == "joins" {
            for (key, label) in [("first", "They join"), ("second", "with")] {
                panel = panel.child(self.joined(&here, held, key, label, board));
            }
        }
        panel
    }

    /// One end of what a group of pieces joins.
    fn joined(
        &self,
        site: &Site,
        node: &Value,
        key: &'static str,
        label: &str,
        board: &Value,
    ) -> El {
        let held = &node[key];
        let part = ["at", "tag", "region"].into_iter();
        let part = { part }.find(|part| held[*part].is_string());
        let now = part.map_or(String::new(), |part| {
            format!("{part}:{}", through(held, part))
        });
        let place = site.clone();
        chooser(
            self.s,
            self.k,
            &site.key(key),
            label,
            &places(board),
            &now,
            move |s, id| {
                let (part, id) = id.split_once(':').unwrap_or(("at", id));
                place.put(s, key, json!({ part: id }))
            },
        )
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
