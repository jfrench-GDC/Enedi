//! The fields of a step that happens on a board.
use super::*;
use enedi_core::boards::play;

const DOES: &[(&str, &str)] = &[
    ("move", "The player moves a piece"),
    ("crossing", "A crossing opens or closes"),
];
const OPENS: &[(&str, &str)] = &[
    ("open", "It opens"),
    ("close", "It closes"),
    ("switch", "It opens if shut, and shuts if open"),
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
            "" if step["do"] != "move" => format!("{called}: it is open now"),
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
            listed(&[&board["edges"], &board["links"]])
                .into_iter()
                .next(),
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
            let mut crossings = listed(&[&board["edges"], &board["links"]]);
            let doc = json!({"boards": boards});
            for (id, name) in &mut crossings {
                let step = json!({"board": board["id"], "crossing": id});
                *name = play::part_name(&doc, &step, "crossing");
            }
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
        panel = panel.child(pick("piece", "Which piece", &listed(&[&board["pieces"]])));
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

fn rows_of_board<'a>(boards: &'a Value, id: &str) -> &'a Value {
    let mut rows = boards.as_array().into_iter().flatten();
    rows.find(|row| row["id"] == id).unwrap_or(&Value::Null)
}
