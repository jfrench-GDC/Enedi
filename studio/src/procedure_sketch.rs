//! The controls for a drawing that the table keeps, and for the things that stand on
//! a real table. Both are made right where a step first needs them.
use super::talk::{WRITERS, asked};
use super::*;
use enedi_core::{props, sketches};
use fields::{Entry, Input};

const DRAWS: &[(&str, &str)] = &[
    ("draw", "Add marks"),
    ("choose", "Point at a mark"),
    ("remove", "Take a mark away"),
    ("restore", "Put a mark back"),
    ("count", "Count the marks"),
];
const WHOSE: &[(&str, &str)] = &[
    ("all", "Any mark"),
    ("own", "The acting player\u{2019}s own"),
    ("others", "Somebody else\u{2019}s"),
];
const NONE: &[(&str, &str)] = &[
    ("refuse", "Refuse the action"),
    ("skip", "Go on without one"),
];
const SEEN: &[(&str, &str)] = &[
    ("all", "Everyone"),
    ("team", "The team of who draws"),
    ("own", "Only who draws"),
];
const STANDS: &[(&str, &str)] = &[
    ("need", "It has to be ready"),
    ("set_up", "Somebody sets it up"),
    ("stop", "It is put aside as it stands"),
    ("resume", "It is set up as it was left"),
    ("fall", "It does not stand any more"),
];
const HOLDS: &[(&str, &str)] = &[
    ("", "Only what needs it waits"),
    ("all", "Every other action waits"),
];

const fn field(key: &'static str, label: &'static str, input: Input) -> Entry {
    Entry { key, label, input }
}

const SKETCH: &[Entry] = &[
    field("do", "What happens", Input::First(DRAWS)),
    field("canvas", "Which drawing", Input::Special),
    field("layer", "On which layer", Input::Special),
    field("by", "Who draws", Input::Special),
    field(
        "most",
        "Most marks in one go",
        Input::Maybe(1, sketches::MOST_AT_ONCE),
    ),
    field("quiet", "They do not say what it is", Input::Flag(false)),
    field("whose", "Which marks", Input::First(WHOSE)),
    field("none", "If there is no such mark", Input::First(NONE)),
    field("prompt", "Question", Input::Words),
    field("as", "Name of the result", Input::Name),
];
const PHYSICAL: &[Entry] = &[
    field("thing", "Which thing", Input::Special),
    field("do", "What happens", Input::One(STANDS)),
    field("by", "Who says so", Input::Special),
    field("agree", "Who has to agree", Input::Special),
    field("prompt", "Question", Input::Words),
    field("as", "Name of the answer", Input::Name),
];

pub(super) fn entries(op: &str) -> &'static [Entry] {
    match op {
        "sketch" => SKETCH,
        _ => PHYSICAL,
    }
}

pub(super) fn matters(step: &Value, key: &str) -> bool {
    let does = step["do"].as_str().unwrap_or("draw");
    if step["op"] == "physical" {
        let asks = ["set_up", "stop", "resume"].contains(&does);
        return asks || ["do", "thing"].contains(&key);
    }
    match key {
        "by" | "most" | "quiet" => does == "draw",
        "whose" => does != "draw",
        "none" => !["draw", "count"].contains(&does),
        "prompt" => does != "count",
        "as" => !["remove", "restore"].contains(&does),
        _ => true,
    }
}

pub(super) fn fresh(op: &str, name: &str, first: &str) -> Value {
    match op {
        "sketch" => json!({"op": "sketch", "canvas": first}),
        _ => json!({"op": "physical", "do": "set_up", "thing": first, "as": name}),
    }
}

pub(super) fn bind(step: &Value, known: &mut Bindings) {
    let name = through(step, "as");
    if name.is_empty() {
        return;
    }
    let mut add = |part: &str, more: &str, kind: &'static str| {
        known.insert(
            format!("{name}{part}"),
            Binding {
                label: format!("{}{more}", pretty(name)),
                kind,
                capture: None,
            },
        );
    };
    if step["op"] == "physical" {
        return add("", "", "boolean");
    }
    for (part, kind) in sketches::results(step) {
        let more = match *part {
            ".by" => ", who drew it",
            ".across" => ", how far across",
            ".up" => ", how far up",
            _ => "",
        };
        add(part, more, kind);
    }
}

/// What the step does, in a line of the outline.
pub(crate) fn sentence(step: &Value) -> String {
    let words = through(step, "prompt");
    if step["op"] == "physical" {
        let what = pretty(through(step, "thing"));
        return match step["do"].as_str().unwrap_or("") {
            "set_up" => format!("Set up {what}"),
            "stop" => format!("Put {what} aside as it stands"),
            "resume" => format!("Set {what} up as it was left"),
            "fall" => format!("{what} does not stand any more"),
            _ => format!("{what} has to be ready"),
        };
    }
    let on = pretty(through(step, "canvas"));
    match step["do"].as_str().unwrap_or("draw") {
        "count" => format!("Count the marks on {on}"),
        _ if !words.is_empty() => words.into(),
        "choose" => format!("Point at a mark on {on}"),
        "remove" => format!("Take a mark off {on}"),
        "restore" => format!("Put a mark back on {on}"),
        _ => format!("Draw on {on}"),
    }
}

fn some(id: &str) -> Value {
    match id {
        "" => Value::Null,
        id => json!(id),
    }
}

impl Editor<'_> {
    /// Who a step asks. `nobody` is what it says when no seat is named.
    fn who_vouches(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
        nobody: &str,
        gm: bool,
    ) -> El {
        let mut rows = choices(&[("", nobody)]);
        let listed = WRITERS[1..].iter().filter(|(id, _)| gm || *id != "gm");
        rows.extend(listed.map(|(id, who)| (id.to_string(), who.to_string())));
        let place = site.clone();
        chooser(
            self.s,
            self.k,
            &site.key(key),
            label,
            &rows,
            through(&step[key], "who"),
            move |s, id| place.put(s, key, asked(id)),
        )
    }

    /// Choose a row of a part of the book, or make a new one there.
    fn one_of(
        &self,
        site: &Site,
        section: &'static str,
        key: &'static str,
        label: &str,
        now: &str,
        (new, stem): (&str, &'static str),
        make: fn(&str) -> Value,
        drop: &'static [&'static str],
    ) -> El {
        let found: Vec<(String, String)> = self
            .definitions(section)
            .map(|row| (pid(row), label_of(row)))
            .collect();
        let (place, making) = (site.clone(), site.clone());
        column()
            .child(chooser(
                self.s,
                self.k,
                &site.key(key),
                label,
                &found,
                now,
                move |s, id| {
                    place.edit(s, |step| {
                        step[key] = json!(id);
                        for gone in drop {
                            step.as_object_mut().map(|step| step.remove(*gone));
                        }
                    })
                },
            ))
            .child(press(
                self.k,
                new,
                site.key(&format!("{key}-new")),
                false,
                move |s| {
                    if let Some(id) = push::add_row(s, section, stem, make) {
                        making.put(s, key, json!(id));
                    }
                },
            ))
    }

    pub(super) fn sketching(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
    ) -> El {
        let now = through(step, "canvas").to_owned();
        let canvas = self.definitions("canvases").find(|row| row["id"] == *now);
        match key {
            "by" => self.who_vouches(site, step, key, label, "The acting player", false),
            "layer" => {
                let mut rows = choices(&[("", "The drawing itself, for everyone")]);
                let layers = canvas.and_then(|row| row["layers"].as_array());
                rows.extend(
                    layers
                        .into_iter()
                        .flatten()
                        .map(|row| (pid(row), label_of(row))),
                );
                let place = site.clone();
                let layer = through(step, "layer");
                chooser(
                    self.s,
                    self.k,
                    &site.key(key),
                    label,
                    &rows,
                    layer,
                    move |s, id| place.put(s, "layer", some(id)),
                )
            }
            _ => {
                let panel = self.one_of(
                    site,
                    "canvases",
                    "canvas",
                    label,
                    &now,
                    ("Make a new drawing", "drawing"),
                    |id| json!({"id": id, "label": pretty(id), "width": 400, "height": 300}),
                    &["layer"],
                );
                match canvas {
                    Some(canvas) => panel.child(self.canvas(&site.child("canvas"), canvas)),
                    None => panel,
                }
            }
        }
    }

    fn canvas(&self, site: &Site, canvas: &Value) -> El {
        let id = pid(canvas);
        let number = |key: &'static str, label: &str, now: i64| {
            let id = id.clone();
            pickers::number(
                self.k,
                self.s,
                &site.key(key),
                label,
                now,
                20..=2000,
                move |s, n| push::edit_row(s, "canvases", &id, |row| row[key] = json!(n)),
            )
        };
        let named = id.clone();
        let mut panel = column()
            .child(self.words(
                &site.key("label"),
                "Name of this drawing",
                through(canvas, "label"),
                move |s, words| {
                    push::edit_row(s, "canvases", &named, |row| row["label"] = json!(words))
                },
            ))
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .flex_wrap()
                    .child(number("width", "How wide", sketches::width(canvas)))
                    .child(number("height", "How high", sketches::height(canvas))),
            );
        let layers = canvas["layers"].as_array().cloned().unwrap_or_default();
        if !layers.is_empty() {
            panel = panel.child(shell::kicker(self.k, "Layers"));
        }
        for (at, layer) in layers.iter().enumerate() {
            let site = site.child(at);
            let (named, seen, gone) = (id.clone(), id.clone(), id.clone());
            panel = panel
                .child(self.words(
                    &site.key("label"),
                    "Name of this layer",
                    through(layer, "label"),
                    move |s, words| {
                        push::edit_row(s, "canvases", &named, |row| {
                            row["layers"][at]["label"] = json!(words)
                        })
                    },
                ))
                .child(chooser(
                    self.s,
                    self.k,
                    &site.key("seen"),
                    "Who sees it",
                    &choices(SEEN),
                    layer["seen"].as_str().unwrap_or("all"),
                    move |s, who| {
                        push::edit_row(s, "canvases", &seen, |row| {
                            row["layers"][at]["seen"] = json!(who)
                        })
                    },
                ))
                .child(press(
                    self.k,
                    "Remove this layer",
                    site.key("remove"),
                    false,
                    move |s| {
                        push::edit_row(s, "canvases", &gone, |row| {
                            if let Some(rows) = row["layers"].as_array_mut() {
                                if at < rows.len() {
                                    rows.remove(at);
                                }
                            }
                        })
                    },
                ));
        }
        if layers.len() >= sketches::MOST_LAYERS {
            return panel;
        }
        let new = push::new_id(&layers, "layer");
        panel.child(press(
            self.k,
            "Add a layer that not everyone sees",
            site.key("layer-new"),
            false,
            move |s| {
                push::edit_row(s, "canvases", &id, |row| {
                    let layer = json!({"id": new, "label": pretty(&new), "seen": "own"});
                    match row["layers"].as_array_mut() {
                        Some(rows) => rows.push(layer),
                        None => row["layers"] = json!([layer]),
                    }
                })
            },
        ))
    }

    pub(super) fn standing(&self, site: &Site, step: &Value, key: &'static str, label: &str) -> El {
        match key {
            "by" => {
                // Words cannot come from the GM's desk.
                let gm = step["do"] != "stop";
                self.who_vouches(site, step, key, label, "The acting player", gm)
            }
            "agree" => self.who_vouches(site, step, key, label, "Nobody else", false),
            _ => {
                let now = through(step, "thing").to_owned();
                let panel = self.one_of(
                    site,
                    "props",
                    "thing",
                    label,
                    &now,
                    ("Describe a new thing", "thing"),
                    |id| json!({"id": id, "label": pretty(id)}),
                    &[],
                );
                match self.definitions("props").find(|row| row["id"] == *now) {
                    Some(prop) => panel.child(self.prop(&site.child("thing"), prop)),
                    None => panel,
                }
            }
        }
    }

    fn prop(&self, site: &Site, prop: &Value) -> El {
        let id = pid(prop);
        let (named, needed) = (id.clone(), id.clone());
        let needs = prop["needs"].as_array().into_iter().flatten();
        let needs: Vec<&str> = needs.filter_map(Value::as_str).collect();
        let holds = match prop["holds"] == true {
            true => "all",
            false => "",
        };
        column()
            .child(self.words(
                &site.key("label"),
                "What it is",
                through(prop, "label"),
                move |s, words| {
                    push::edit_row(s, "props", &named, |row| row["label"] = json!(words))
                },
            ))
            .child(self.words(
                &site.key("needs"),
                "What people need for it, with commas between",
                &needs.join(", "),
                move |s, words| {
                    let all: Vec<&str> = (words.split(','))
                        .map(str::trim)
                        .filter(|one| !one.is_empty())
                        .take(props::MOST_NEEDS)
                        .collect();
                    push::edit_row(s, "props", &needed, |row| row["needs"] = json!(all))
                },
            ))
            .child(chooser(
                self.s,
                self.k,
                &site.key("holds"),
                "While it is away",
                &choices(HOLDS),
                holds,
                move |s, id_now| {
                    push::edit_row(s, "props", &id, |row| row["holds"] = json!(id_now == "all"))
                },
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_step_is_whole_once_it_names_its_thing() {
        let (draw, stand) = (fresh("sketch", "x", "map"), fresh("physical", "x", "tower"));
        assert!(sketches::faults(&draw, true, true).is_empty(), "{draw}");
        assert!(props::faults(&stand, true).is_empty(), "{stand}");
        assert!(!sentence(&draw).is_empty() && !sentence(&stand).is_empty());
    }
}
