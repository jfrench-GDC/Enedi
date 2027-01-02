//! The controls for a spinner, and for a rule that counts what was done.
use super::*;
use enedi_core::history::{self, ANY};
use enedi_core::{contests, spinners};
use fields::{Entry, Input};

const BY: &[(&str, &str)] = &[
    ("self", "This player"),
    ("others", "The other players"),
    ("anyone", "Anyone"),
];
const SINCE: &[(&str, &str)] = &[
    ("turn", "This turn"),
    ("phase", "This phase"),
    ("round", "This round"),
    ("game", "The whole game"),
];

pub(super) fn entries() -> &'static [Entry] {
    static SPIN: [Entry; 2] = [
        Entry {
            key: "parts",
            label: "Parts",
            input: Input::Special,
        },
        Entry {
            key: "as",
            label: "Name of what comes up",
            input: Input::Name,
        },
    ];
    &SPIN
}

pub(super) fn fresh(name: &str) -> Value {
    json!({"op":"spin", "as":name, "parts":[part("part-1"), part("part-2")]})
}

fn part(id: &str) -> Value {
    json!({"id": id, "label": pretty(id), "width": literal("number", 1)})
}

/// A spin leaves which part came up, and its number when the parts have one.
pub(super) fn bind(step: &Value, known: &mut Bindings) {
    let name = through(step, "as");
    if name.is_empty() {
        return;
    }
    let label = step["label"].as_str().map(str::to_owned);
    let label = label.unwrap_or_else(|| pretty(name));
    let kind = if spinners::worth(step) {
        "number"
    } else {
        "text"
    };
    for (id, kind) in [(contests::ledger(name), "grade"), (name.to_owned(), kind)] {
        known.insert(
            id,
            Binding {
                label: label.clone(),
                kind,
                capture: None,
            },
        );
    }
}

/// Every part of a spinner, for a rule that asks which one came up.
pub(super) fn came_up(step: &Value) -> Vec<(String, String)> {
    let rows = step["parts"].as_array().into_iter().flatten();
    rows.map(|part| (pid(part), label_of(part))).collect()
}

/// A count of everything done, when this book has anything to do.
pub(super) fn first_done(doc: &serde_json::Map<String, Value>) -> Option<Value> {
    let rows = doc.get("procedures").and_then(Value::as_array);
    let some = rows.is_some_and(|rows| !rows.is_empty());
    some.then(|| json!({"done": ANY, "since": "game"}))
}

impl Editor<'_> {
    pub(super) fn parts(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let list = site.child("parts");
        let rows = step["parts"].as_array().cloned().unwrap_or_default();
        let mut panel = column()
            .child(shell::kicker(self.k, label))
            .child(shell::prose(
                self.k,
                "A part twice as wide comes up twice as often. A part with no width stays closed.",
            ));
        for (i, row) in rows.iter().enumerate() {
            let at = list.child(i);
            let (place, all) = (at.clone(), list.clone());
            panel = panel
                .child(self.words(
                    &at.key("label"),
                    "Name of this part",
                    through(row, "label"),
                    move |s, words| place.put(s, "label", json!(words)),
                ))
                .child(self.expression(&at, "width", "How wide", &row["width"], known, "number", 1))
                .child(self.maybe(
                    &at,
                    row,
                    "worth",
                    "The number it gives",
                    known,
                    literal("number", 1),
                ))
                .child(press(
                    self.k,
                    "Remove this part",
                    at.key("remove"),
                    false,
                    move |s| all.drop_row(s, i),
                ));
        }
        let new = (1..)
            .map(|n| format!("part-{n}"))
            .find(|id| rows.iter().all(|row| row["id"] != id.as_str()))
            .unwrap_or_default();
        let place = site.clone();
        panel.child(press(
            self.k,
            "Add a part",
            site.key("parts"),
            false,
            move |s| place.push(s, "parts", part(&new)),
        ))
    }

    /// What was done, by whom, and since when.
    pub(super) fn counting(
        &self,
        site: &Site,
        node: &Value,
        store: impl Fn(&mut Studio, Value) + Clone + 'static,
    ) -> El {
        let with = move |node: &Value, field: &str, value: Value| {
            let mut next = node.clone();
            if value.is_null() {
                next.as_object_mut().map(|row| row.remove(field));
            } else {
                next[field] = value;
            }
            next
        };
        let procedures = self.named("procedures");
        let every = node["done"] == ANY;
        let (keep, now) = (store.clone(), node.clone());
        let first = procedures.first().map(|(id, _)| id.clone());
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("done"),
            "Count",
            &choices(&[(ANY, "Every action"), ("some", "Only some actions")]),
            if every { ANY } else { "some" },
            move |s, pick| {
                let done = match pick {
                    ANY => json!(ANY),
                    _ => json!(first.iter().collect::<Vec<_>>()),
                };
                keep(s, with(&now, "done", done));
            },
        ));
        let held = fields::string_list(&node["done"]);
        for (id, label) in procedures.iter().filter(|_| !every) {
            let on = held.contains(id);
            let (keep, now, id, held) = (store.clone(), node.clone(), id.clone(), held.clone());
            let key = site.key(&format!("done/{id}"));
            panel = panel.child(pickers::switch(self.k, label, &key, on, move |s| {
                let mut held = held.clone();
                match on {
                    true => held.retain(|one| *one != id),
                    false => held.push(id.clone()),
                }
                keep(s, with(&now, "done", json!(held)));
            }));
        }
        let (keep, now) = (store.clone(), node.clone());
        panel = panel.child(chooser(
            self.s,
            self.k,
            &site.key("by"),
            "Done by",
            &choices(BY),
            node["by"].as_str().unwrap_or("self"),
            move |s, by| keep(s, with(&now, "by", json!(by))),
        ));
        let phases = (self.doc.get("turns")).is_some_and(|turns| {
            turns["phases"]
                .as_array()
                .is_some_and(|rows| !rows.is_empty())
        });
        let mut since = choices(SINCE);
        since.retain(|(id, _)| id != "phase" || phases || node["since"] == "phase");
        since.extend(procedures.iter().map(|(id, label)| {
            (
                format!("played.{id}"),
                format!("Since {label} was last played"),
            )
        }));
        let (keep, now) = (store.clone(), node.clone());
        panel = panel.child(chooser(
            self.s,
            self.k,
            &site.key("since"),
            "Count from",
            &since,
            &history::window(node),
            move |s, pick| {
                let since = match pick.strip_prefix("played.") {
                    Some(id) => json!({ "played": id }),
                    None => json!(pick),
                };
                keep(s, with(&now, "since", since));
            },
        ));
        let (on, now) = (node["distinct"] == true, node.clone());
        panel.child(pickers::switch(
            self.k,
            "Count each action only once",
            &site.key("distinct"),
            on,
            move |s| {
                let distinct = if on { Value::Null } else { json!(true) };
                store(s, with(&now, "distinct", distinct));
            },
        ))
    }
}

/// Whether this action may begin when it cannot be finished.
pub(in crate::procedure_ui) fn to_finish(s: &Studio, k: &Kit, proc: &Value) -> El {
    let mut panel = column();
    if !s.book_editable() || proc["reference"] == true || proc["player_action"] != true {
        return panel;
    }
    let site = Site::new(s, proc, String::new());
    let rule = &proc["whole"];
    let now = match rule {
        Value::Object(_) => "best",
        _ if *rule == true => "any",
        _ => "no",
    };
    let place = site.clone();
    panel = panel.child(chooser(
        s,
        k,
        &site.key("whole"),
        "If the player could get stuck part way",
        &choices(&[
            ("no", "Let them start anyway"),
            ("any", "Offer only what can be finished"),
            ("best", "Offer only the best way to finish"),
        ]),
        now,
        move |s, pick| {
            let rule = match pick {
                "any" => json!(true),
                "best" => json!({"most": [literal("number", 0)]}),
                _ => Value::Null,
            };
            place.edit(s, |proc| match rule {
                Value::Null => {
                    proc.as_object_mut().map(|row| row.remove("whole"));
                }
                rule => proc["whole"] = rule,
            });
        },
    ));
    if now == "no" {
        return panel;
    }
    panel = panel.child(shell::prose(
        k,
        "This looks ahead through the player's own choices. It stops at dice, hidden cards and other players, and leaves those open.",
    ));
    let rows = rule["most"].as_array().cloned().unwrap_or_default();
    let editor = Editor::new(s, k, proc, false);
    let known = editor.captures_before(usize::MAX);
    let list = site.child("whole").child("most");
    for (i, node) in rows.iter().enumerate() {
        let title = match i {
            0 => "The best way has the most",
            _ => "If that is even, the most",
        };
        let at = list.child(i);
        panel = panel.child(editor.expr(&at, node, title, &known, "number", 0, None));
        if rows.len() > 1 {
            let all = list.clone();
            panel = panel.child(press(
                k,
                "Remove this measure",
                at.key("remove"),
                false,
                move |s| all.drop_row(s, i),
            ));
        }
    }
    if now == "best" {
        let whole = site.child("whole");
        panel = panel.child(press(
            k,
            "Add a measure for when that is even",
            site.key("whole-add"),
            false,
            move |s| whole.push(s, "most", literal("number", 0)),
        ));
    }
    panel
}
