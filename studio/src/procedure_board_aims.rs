//! The steps that turn a piece, aim at one, sweep an area or drive a set way.
use super::*;

const AREAS: &[(&str, &str)] = &[
    ("burst", "All round one place"),
    ("line", "A straight line from a piece"),
    ("cone", "A cone from a piece"),
];
const PARTS: &[(&str, &str)] = &[
    ("ahead", "One place ahead"),
    ("back", "One place back"),
    ("left", "Turn left"),
    ("right", "Turn right"),
    ("around", "Turn around"),
];
/// Where something has to lie, seen from a piece that faces one way.
const ARC: &[(&str, &str)] = &[
    ("", "On any side of it"),
    ("ahead", "Straight ahead of it"),
    ("front", "In front of it"),
    ("side", "Beside it"),
    ("back", "Behind it"),
];
const FLANK: &[(&str, &str)] = &[
    ("", "Whichever way the other piece faces"),
    ("ahead", "The other piece looks straight at it"),
    ("front", "The other piece has it in front"),
    ("side", "The other piece has it beside it"),
    ("back", "The other piece has it behind its back"),
];

/// A step of one of these kinds as it begins.
pub(super) fn fresh(does: &str, board: &Value, piece: &Value) -> Value {
    let near = json!({"near": {"of": piece, "least": 1, "most": 1}});
    let mut step = json!({"op": "board", "do": does, "board": board});
    let more = match does {
        "face" => json!({"piece": piece}),
        "drive" => json!({"piece": piece, "way": ["ahead"]}),
        "sweep" => json!({"whose": "others", "area": "burst", "spaces": literal("number", 1),
            "to": near}),
        _ => json!({"whose": "others", "from": near}),
    };
    if let (Some(step), Value::Object(more)) = (step.as_object_mut(), more) {
        step.extend(more);
    }
    step
}

/// Whether any rule of these steps sweeps an area, so that a later one can mean it.
fn sweeps(steps: &Value) -> bool {
    let mut rows = steps.as_array().into_iter().flatten();
    rows.any(|step| {
        step["do"] == "sweep"
            || ["steps", "then", "else"]
                .iter()
                .any(|key| sweeps(&step[key]))
    })
}

impl Editor<'_> {
    pub(super) fn swept(&self) -> bool {
        let rows = self.doc.get("procedures").and_then(Value::as_array);
        rows.into_iter().flatten().any(|row| sweeps(&row["steps"]))
    }

    pub(super) fn aim_step(
        &self,
        site: &Site,
        step: &Value,
        board: &Value,
        pieces: &[(String, String)],
        known: &Bindings,
    ) -> El {
        let does = through(step, "do").to_owned();
        let turns = matches!(does.as_str(), "face" | "drive");
        let pieces: Vec<(String, String)> = match turns {
            true => {
                let faces = |id: &str| {
                    let mut rows = board["pieces"].as_array().into_iter().flatten();
                    rows.any(|row| row["id"] == id && row["faces"] == true)
                };
                pieces.iter().filter(|(id, _)| faces(id)).cloned().collect()
            }
            false => pieces.to_vec(),
        };
        if turns && pieces.is_empty() {
            return shell::prose(
                self.k,
                "On the Boards page, let one of the pieces face one way first.",
            );
        }
        let flag = |key: &'static str, label: &str| {
            let (place, on) = (site.clone(), step[key] == true);
            pickers::switch(self.k, label, &site.key(key), on, move |s| {
                place.put(s, key, if on { Value::Null } else { json!(true) })
            })
        };
        let reach = |label: &str| {
            self.expression(site, "spaces", label, &step["spaces"], known, "number", 1)
        };
        let mut panel = column().child(self.which_pieces(site, step, &pieces, !turns, false));
        match does.as_str() {
            "sweep" => {
                let place = site.clone();
                let first = json!(pieces.first().map(|(id, _)| id));
                panel = panel
                    .child(chooser(
                        self.s,
                        self.k,
                        &site.key("area"),
                        "What it covers",
                        &choices(AREAS),
                        through(step, "area"),
                        move |s, id| {
                            place.edit(s, |step| {
                                step["area"] = json!(id);
                                let near = step["to"]["near"].is_object();
                                if id != "burst" {
                                    // It goes out from a piece, and nothing else counts.
                                    let of = match near {
                                        true => step["to"]["near"]["of"].clone(),
                                        false => first.clone(),
                                    };
                                    step["to"] = json!({"near": {"least": 1, "most": 1}});
                                    if of.is_string() {
                                        step["to"]["near"]["of"] = of;
                                    }
                                }
                            })
                        },
                    ))
                    .child(reach("How many places it reaches"));
                let words = "Where its middle can be";
                panel = panel
                    .child(match step["area"] == "burst" {
                        true => self.where_is(site, step, "to", words, board, known),
                        false => self.goes_out(site, step, board, &pieces),
                    })
                    .child(flag("sees", "It stops at what nobody sees past"));
            }
            _ => {
                let words = "Where it is now";
                panel = panel.child(self.where_is(site, step, "from", words, board, known));
            }
        }
        if does == "face" {
            let (place, on) = (site.clone(), !step["spaces"].is_null());
            panel = panel.child(pickers::switch(
                self.k,
                "Turn it by a set amount",
                &site.key("far"),
                on,
                move |s| {
                    let by = if on {
                        Value::Null
                    } else {
                        literal("number", 1)
                    };
                    place.put(s, "spaces", by)
                },
            ));
            if on {
                panel = panel.child(reach("How many sides to the right"));
            }
        }
        if does == "drive" {
            panel = panel.child(self.way(site, step));
        }
        panel.child(flag("optional", "The player may say no"))
    }

    /// From which piece a line or a cone goes out, and by which of its sides.
    fn goes_out(
        &self,
        site: &Site,
        step: &Value,
        board: &Value,
        pieces: &[(String, String)],
    ) -> El {
        let near = &step["to"]["near"];
        let mut options = choices(&[("", "The piece that moved")]);
        options.extend(
            pieces
                .iter()
                .map(|(id, name)| (id.clone(), format!("The player's own {name}"))),
        );
        let set = {
            let place = site.clone();
            move |s: &mut Studio, key: &'static str, value: Value| {
                place.edit(s, |step| {
                    let Some(near) = step["to"]["near"].as_object_mut() else {
                        return;
                    };
                    match value.is_null() {
                        true => drop(near.remove(key)),
                        false => drop(near.insert(key.to_owned(), value.clone())),
                    }
                })
            }
        };
        let (of, at) = (set.clone(), site.child("to").child("near"));
        column()
            .child(chooser(
                self.s,
                self.k,
                &at.key("of"),
                "From which piece",
                &options,
                through(near, "of"),
                move |s, id| {
                    of(
                        s,
                        "of",
                        if id.is_empty() {
                            Value::Null
                        } else {
                            json!(id)
                        },
                    )
                },
            ))
            .child(self.sides_of(&at, board, near, false, set))
    }

    /// The parts of a set way, in order.
    fn way(&self, site: &Site, step: &Value) -> El {
        let parts: Vec<Value> = step["way"].as_array().cloned().unwrap_or_default();
        let mut panel = column();
        let mut options = choices(PARTS);
        options.push((String::new(), "Leave this out".into()));
        for (at, part) in parts.iter().enumerate() {
            let (place, held) = (site.clone(), parts.clone());
            panel = panel.child(chooser(
                self.s,
                self.k,
                &site.key(&format!("way-{at}")),
                &format!("Part {}", at + 1),
                &options,
                part.as_str().unwrap_or(""),
                move |s, id| {
                    let mut held = held.clone();
                    match id {
                        "" => drop(held.remove(at)),
                        id => held[at] = json!(id),
                    }
                    place.put(s, "way", json!(held));
                },
            ));
        }
        let (place, held) = (site.clone(), parts);
        panel.child(chooser(
            self.s,
            self.k,
            &site.key("way"),
            "Then",
            &choices(PARTS),
            "",
            move |s, id| {
                let mut held = held.clone();
                held.push(json!(id));
                place.put(s, "way", json!(held));
            },
        ))
    }

    /// On which side of a piece something lies, for a piece that has sides.
    pub(super) fn sides_of(
        &self,
        at: &Site,
        board: &Value,
        near: &Value,
        of_pieces: bool,
        set: impl Fn(&mut Studio, &'static str, Value) + Clone + 'static,
    ) -> El {
        let mut rows = board["pieces"].as_array().into_iter().flatten();
        let any = rows.clone().any(|row| row["faces"] == true);
        let own = match near["of"].as_str() {
            Some(of) => rows.any(|row| row["id"] == of && row["faces"] == true),
            None => any,
        };
        let mut panel = column();
        for (shown, key, label, list) in [
            (own, "arc", "Seen from that piece", ARC),
            (
                any && of_pieces,
                "flank",
                "Seen from the other piece",
                FLANK,
            ),
        ] {
            if !shown {
                continue;
            }
            let set = set.clone();
            panel = panel.child(chooser(
                self.s,
                self.k,
                &at.key(key),
                label,
                &choices(list),
                through(near, key),
                move |s, id| {
                    set(
                        s,
                        key,
                        if id.is_empty() {
                            Value::Null
                        } else {
                            json!(id)
                        },
                    )
                },
            ));
        }
        panel
    }
}
