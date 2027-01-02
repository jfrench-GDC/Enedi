//! The controls for an event that others can answer before it counts.
//!
//! One action announces what is about to happen. Another says that it is played
//! in answer to it, and changes it. An answer can be answered the same way.
use super::*;
use enedi_core::responses::{self, ANY};
use fields::{Entry, Input};

const WHO: &[(&str, &str)] = &[
    ("everyone", "Everyone at the table"),
    ("others", "Every other player"),
    ("target", "Whoever this is aimed at"),
    ("next", "Only the next player"),
    ("previous", "Only the player before"),
];
const DOES: &[(&str, &str)] = &[
    ("prevent", "Stop some of it"),
    ("make", "Change how much it is"),
    ("counter", "Stop all of it"),
    ("redirect", "Turn it on somebody else"),
];
/// What a rule can read about an event. `{}` is what it is called.
const READS: &[(&str, &str)] = &[
    ("amount", "{}: how much is left"),
    ("was", "{}: how much it was at first"),
    ("prevented", "{}: how much was stopped"),
    ("countered", "{}: all of it was stopped"),
    ("at_me", "{}: it is about this player"),
    ("by_me", "{}: this player caused it"),
];

pub(super) fn entries(op: &str) -> &'static [Entry] {
    const fn special(key: &'static str, label: &'static str) -> Entry {
        Entry {
            key,
            label,
            input: Input::Special,
        }
    }
    static RESPOND: [Entry; 9] = [
        special("event", "What is about to happen"),
        special("label", "Name of it"),
        special("amount", "How much of it"),
        special("target", "Who it is about"),
        Entry {
            key: "who",
            label: "Who can answer",
            input: Input::First(WHO),
        },
        Entry {
            key: "target_first",
            label: "Ask the one it is about first",
            input: Input::Flag(false),
        },
        Entry {
            key: "hide",
            label: "Ask everyone, so nobody learns who could answer",
            input: Input::Flag(false),
        },
        Entry {
            key: "prompt",
            label: "Question",
            input: Input::Words,
        },
        Entry {
            key: "as",
            label: "Name of what is left of it",
            input: Input::Name,
        },
    ];
    static AFFECT: [Entry; 3] = [
        Entry {
            key: "do",
            label: "What this does to it",
            input: Input::One(DOES),
        },
        special("amount", "How much"),
        special("to", "Who it goes to now"),
    ];
    match op {
        "respond" => &RESPOND,
        "affect" => &AFFECT,
        _ => &[],
    }
}

pub(super) fn matters(step: &Value, key: &str) -> bool {
    let who = step["who"].as_str().unwrap_or("everyone");
    match (through(step, "op"), key) {
        ("affect", "amount") => matches!(through(step, "do"), "prevent" | "make"),
        ("affect", "to") => step["do"] == "redirect",
        (_, "target_first") => matches!(who, "everyone" | "others") && step["target"].is_string(),
        _ => true,
    }
}

pub(super) fn fresh(op: &str, name: &str, doc: &serde_json::Map<String, Value>) -> Option<Value> {
    Some(match op {
        "respond" => {
            // A new step announces something new, until its author says otherwise.
            let (event, label) = new_event(&Value::Object(doc.clone()));
            json!({"op":"respond", "as":name, "event":event, "label":label,
                "amount":literal("number", 1), "target":"other",
                "prompt":"Do you answer this?"})
        }
        "affect" => json!({"op":"affect", "do":"prevent", "amount":literal("number", 1)}),
        _ => return None,
    })
}

fn new_event(doc: &Value) -> (String, String) {
    let taken = responses::events(doc);
    let id = (1..)
        .map(|n| format!("event-{n}"))
        .find(|id| !taken.contains_key(id))
        .unwrap_or_default();
    let label = pretty(&id);
    (id, label)
}

/// Only an answer has something to change.
pub(super) fn can_follow(op: &str, known: &Bindings) -> bool {
    op != "affect" || known.contains_key(&responses::ledger(""))
}

/// What an answer can read before its first step.
pub(super) fn at_the_start(proc: &Value) -> Bindings {
    let mut known = Bindings::new();
    if proc["responds"].is_object() {
        known.insert(responses::ledger(""), event("What this answers".into()));
    }
    known
}

fn event(label: String) -> Binding {
    Binding {
        label,
        kind: "event",
        capture: None,
    }
}

/// An event leaves how much is left of it, and what became of it.
pub(super) fn bind(step: &Value, known: &mut Bindings) {
    let name = through(step, "as");
    if step["op"] != "respond" || name.is_empty() {
        return;
    }
    let label = step["label"].as_str().map(str::to_owned);
    let label = label.unwrap_or_else(|| pretty(name));
    known.insert(responses::ledger(name), event(label.clone()));
    let left = Binding {
        label,
        kind: "number",
        capture: None,
    };
    known.insert(name.into(), left);
}

fn events(known: &Bindings) -> impl Iterator<Item = (&str, &Binding)> {
    (known.iter()).filter_map(|(id, row)| Some((id.strip_prefix("event.")?, row)))
}

/// What a target chooser calls one side of an event.
pub(super) fn key_of(node: &Value) -> Option<String> {
    let name = node["event"].as_str()?;
    let who = node["who"].as_str().unwrap_or("target");
    Some(format!("event/{name}/{who}"))
}

/// Write a field of every step that announces this event.
fn rename(node: &mut Value, event: &str, label: &str) {
    match node {
        Value::Array(rows) => rows.iter_mut().for_each(|row| rename(row, event, label)),
        Value::Object(map) => {
            if map.get("op").is_some_and(|op| op == "respond")
                && map.get("event").is_some_and(|id| id == event)
            {
                map.insert("label".into(), json!(label));
            }
            map.values_mut().for_each(|row| rename(row, event, label));
        }
        _ => {}
    }
}

/// On the page that says when an action can be played: what it answers.
pub(in crate::procedure_ui) fn played_in_answer(s: &Studio, k: &Kit, proc: &Value) -> El {
    let panel = column().child(paper::label(k, "Played in answer to something"));
    if !s.book_editable() || proc["reference"] == true {
        return column();
    }
    let doc = Value::Object(document_map(s));
    let site = Site::new(s, proc, String::new());
    let held = &proc["responds"];
    let now = fields::string_list(&held["to"]);
    let mut choices: Vec<(String, String)> = responses::events(&doc).into_iter().collect();
    let others = doc["procedures"].as_array().into_iter().flatten();
    let others: Vec<_> = others
        .filter(|row| row["responds"].is_object() && row["id"] != proc["id"])
        .collect();
    if !others.is_empty() || !now.is_empty() {
        choices.push((ANY.into(), "Any other answer".into()));
    }
    for row in others {
        let label = format!("The answer {}", label_of(row));
        choices.push((format!("{ANY}.{}", pid(row)), label));
    }
    if choices.is_empty() {
        return panel.child(shell::prose(
            k,
            "Nothing waits for an answer yet. Add the step “Let others answer before it happens” to an action, then choose it here.",
        ));
    }
    let mut panel = panel.child(shell::prose(
        k,
        "Choose what it answers. Players are then asked when it is about to happen, and cannot play it at other times.",
    ));
    for (id, label) in choices {
        let (place, on) = (site.clone(), now.contains(&id));
        let key = site.key(&format!("answers/{id}"));
        panel = panel.child(pickers::switch(k, &label, &key, on, move |s| {
            place.edit(s, |proc| toggle(proc, &id));
        }));
    }
    if !held.is_object() {
        return panel;
    }
    let (must, first) = (site.child("responds"), site.child("responds"));
    let on = held["must"] == true;
    panel
        .child(pickers::switch(
            k,
            "It happens by itself, without asking",
            &must.key("must"),
            on,
            move |s| must.put(s, "must", if on { Value::Null } else { json!(true) }),
        ))
        .child(pickers::number(
            k,
            s,
            &first.key("priority"),
            "Priority (the highest goes first)",
            held["priority"].as_i64().unwrap_or(0),
            -99..=99,
            move |s, next| {
                let next = (next != 0).then(|| json!(next));
                first.put(s, "priority", next.unwrap_or_default());
            },
        ))
}

fn toggle(proc: &mut Value, id: &str) {
    let mut to = fields::string_list(&proc["responds"]["to"]);
    match to.iter().position(|one| one == id) {
        Some(at) => {
            to.remove(at);
        }
        None => to.push(id.into()),
    }
    if to.is_empty() {
        proc.as_object_mut().map(|row| row.remove("responds"));
    } else {
        proc["responds"]["to"] = json!(to);
    }
}

impl Editor<'_> {
    /// What is about to happen. Several actions can announce the same thing.
    fn which_event(&self, site: &Site, step: &Value, label: &str) -> El {
        let doc = Value::Object(self.doc.clone());
        let known = responses::events(&doc);
        let now = through(step, "event").to_owned();
        let rows: Vec<_> = known.clone().into_iter().collect();
        let (place, name) = (site.clone(), site.key("label"));
        let typed = name.clone();
        let panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("event"),
            label,
            &rows,
            &now,
            move |s, pick| {
                let label = known.get(pick).cloned().unwrap_or_default();
                s.drafts.remove(&typed);
                place.edit(s, |step| {
                    step["event"] = json!(pick);
                    step["label"] = json!(label);
                });
            },
        ));
        let place = site.clone();
        panel.child(press(
            self.k,
            "Announce something new",
            site.key("event-new"),
            false,
            move |s| {
                let (event, label) = new_event(&Value::Object(document_map(s)));
                s.drafts.remove(&name);
                place.edit(s, |step| {
                    step["event"] = json!(event);
                    step["label"] = json!(label);
                });
            },
        ))
    }

    /// What an event is called, everywhere it is announced.
    fn event_name(&self, site: &Site, step: &Value, label: &str) -> El {
        let id = through(step, "event").to_owned();
        let now = through(step, "label");
        self.words(&site.key("label"), label, now, move |s, words| {
            if words.is_empty() || !s.book_editable() {
                return;
            }
            let mut doc = document_map(s);
            if let Some(rows) = doc.get_mut("procedures") {
                rename(rows, &id, &words);
            }
            snapshot(s);
            save_document(s, doc);
        })
    }

    pub(super) fn answering(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
        known: &Bindings,
    ) -> El {
        match key {
            "event" => self.which_event(site, step, label),
            "label" => self.event_name(site, step, label),
            "amount" => self
                .expression(site, key, label, &step[key], known, "number", 1)
                .key(site.key(key)),
            _ => {
                let mut rows = vec![("self".to_owned(), json!("self"), "The acting character")];
                match key {
                    "to" => rows.push(("by".into(), json!("by"), "Whoever caused it")),
                    _ => rows.push(("other".into(), json!("other"), "Whoever this is aimed at")),
                }
                let mut rows: Vec<_> = (rows.into_iter())
                    .map(|(key, node, label)| (key, node, label.to_owned()))
                    .collect();
                if key == "target" {
                    rows.insert(
                        0,
                        (String::new(), Value::Null, "Nobody in particular".into()),
                    );
                }
                rows.extend(self.picked_seats(known));
                let shown: Vec<_> = (rows.iter())
                    .map(|(key, _, label)| (key.clone(), label.clone()))
                    .collect();
                let now = rows.iter().find(|(_, node, _)| *node == step[key]);
                let now = now.map_or(String::new(), |(key, _, _)| key.clone());
                let place = site.clone();
                chooser(
                    self.s,
                    self.k,
                    &site.key(key),
                    label,
                    &shown,
                    &now,
                    move |s, pick| {
                        let node = rows.iter().find(|(key, _, _)| key == pick);
                        let node = node.map_or(Value::Null, |(_, node, _)| node.clone());
                        place.put(s, key, node);
                    },
                )
            }
        }
    }

    /// Both sides of every event so far, for a step that changes somebody.
    pub(super) fn event_seats(&self, known: &Bindings) -> Vec<(String, Value, String)> {
        let mut rows = vec![];
        for (name, row) in events(known) {
            for (who, label) in [
                ("target", "Whoever it is about"),
                ("by", "Whoever caused it"),
            ] {
                let node = match who {
                    "by" => json!({"event": name, "who": "by"}),
                    _ => json!({"event": name}),
                };
                let key = key_of(&node).unwrap_or_default();
                rows.push((key, node, format!("{}: {label}", row.label)));
            }
        }
        rows
    }

    fn event_readings(&self, known: &Bindings, kind: &str) -> Vec<(String, String, Value)> {
        let mut rows = vec![];
        for (name, row) in events(known) {
            for (what, words) in READS {
                let number = responses::READS.iter().find(|(id, _)| id == what);
                if number.is_some_and(|(_, number)| *number == (kind == "number")) {
                    let node = json!({"event": name, "what": what});
                    let label = words.replace("{}", &row.label);
                    rows.push((format!("{name}/{what}"), label, node));
                }
            }
        }
        rows
    }

    pub(super) fn first_event(&self, known: &Bindings, kind: &str) -> Option<Value> {
        let rows = self.event_readings(known, kind);
        rows.into_iter().next().map(|row| row.2)
    }

    pub(super) fn of_event(
        &self,
        site: &Site,
        node: &Value,
        known: &Bindings,
        kind: &str,
        store: impl Fn(&mut Studio, Value) + Clone + 'static,
    ) -> El {
        let rows = self.event_readings(known, kind);
        let listed: Vec<_> = (rows.iter())
            .map(|(key, label, _)| (key.clone(), label.clone()))
            .collect();
        let what = node["what"].as_str().unwrap_or("amount");
        let now = format!("{}/{what}", through(node, "event"));
        chooser(
            self.s,
            self.k,
            &site.key("event"),
            "Read",
            &listed,
            &now,
            move |s, pick| {
                if let Some((_, _, node)) = rows.iter().find(|(key, _, _)| key == pick) {
                    store(s, node.clone());
                }
            },
        )
    }
}
