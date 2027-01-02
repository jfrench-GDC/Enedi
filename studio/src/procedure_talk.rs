//! What people at the table write down, and who agrees with it.
//!
//! An author says what has to be measured or looked at, who does it, who can
//! object and who settles it. This file draws those choices and writes the
//! `observe` step. A control shows up once it has something to decide.
//!
//! It also draws who hears an answer, for messages that not everyone may read.
use super::*;
use enedi_core::{seats, table_talk};
use fields::{Entry, Input};

const KINDS: &[(&str, &str)] = &[("number", "A number"), ("boolean", "Yes or no")];
const WRITERS: &[(&str, &str)] = &[
    ("", "The acting player"),
    ("target", "Whoever this is aimed at"),
    ("next", "The next player"),
    ("previous", "The player before"),
    ("others", "Every other player"),
    ("everyone", "Everyone"),
    ("team", "The rest of the team"),
    ("rivals", "Every other team"),
    ("gm", "The GM"),
];
const JUDGES: &[(&str, &str)] = &[
    ("gm", "The GM"),
    ("self", "The acting player"),
    ("target", "Whoever this is aimed at"),
    ("next", "The next player"),
    ("previous", "The player before"),
];

const fn row(key: &'static str, label: &'static str, input: Input) -> Entry {
    Entry { key, label, input }
}

const ENTRIES: &[Entry] = &[
    row("corrects", "What it is for", Input::Special),
    row(
        "takes_back",
        "Take back the last correction",
        Input::Flag(false),
    ),
    row("whose", "Whose result", Input::Special),
    row("prompt", "What somebody measures or looks at", Input::Words),
    row("type", "What they write down", Input::Special),
    row("unit", "Counted in", Input::Words),
    row("range", "What can be true", Input::Special),
    row("by", "Who writes it down", Input::Special),
    row("reason", "They give a reason", Input::Flag(false)),
    row("agree", "Who can object", Input::Special),
    row("judge", "If they do not agree", Input::Special),
    row("shown", "Who can read it", Input::Special),
    row("as", "Name of the result", Input::Name),
];

pub(super) fn entries() -> &'static [Entry] {
    ENTRIES
}

pub(super) fn matters(step: &Value, key: &str) -> bool {
    match key {
        "takes_back" | "whose" => step["corrects"].is_string(),
        // Taking a correction back asks nobody for a new result.
        "prompt" | "type" | "by" if backs(step) => false,
        "unit" | "range" => kind(step) == "number" && !backs(step),
        "judge" => disputed(step),
        // The GM's desk has no box for words.
        "reason" => backs(step) || step["by"]["who"] != table_talk::GM,
        _ => true,
    }
}

pub(super) fn fresh(name: &str) -> Value {
    json!({"op": "observe", "as": name, "prompt": usual("number"), "type": "number",
        "range": {"from": literal("number", 0), "to": literal("number", 100)}})
}

fn kind(step: &Value) -> &'static str {
    match step["type"] == "boolean" {
        true => "boolean",
        false => "number",
    }
}

fn asked(who: &str) -> Value {
    match who {
        "" => Value::Null,
        who => json!({ "who": who }),
    }
}

/// Whether two people can say different things, so that somebody settles it.
fn disputed(step: &Value) -> bool {
    !step["agree"].is_null() || !backs(step) && seats::several(through(&step["by"], "who"))
}

fn backs(step: &Value) -> bool {
    step["takes_back"] == true
}

/// What a step asks until an author words it.
fn usual(kind: &str) -> &'static str {
    match kind {
        "boolean" => "Did it work?",
        _ => "What did you measure?",
    }
}

/// Drop what the rest of the step leaves no use for.
fn mend(step: &mut serde_json::Map<String, Value>) {
    let now = Value::Object(step.clone());
    for key in ["unit", "range", "judge", "reason", "takes_back", "whose"] {
        if !matters(&now, key) && !(backs(&now) && matches!(key, "unit" | "range")) {
            step.remove(key);
        }
    }
    if KINDS.iter().any(|(id, _)| now["prompt"] == usual(id)) {
        step.insert("prompt".into(), json!(usual(kind(&now))));
    }
    if kind(&now) == "number" && now["range"].is_null() {
        step.insert("range".into(), fresh("")["range"].clone());
    }
}

/// What later steps can read once a result is settled.
pub(super) fn bind(step: &Value, known: &mut Bindings) {
    let id = through(step, "as");
    if id.is_empty() {
        return;
    }
    let kind = kind(step);
    let entry = |label: String| Binding {
        label,
        kind,
        capture: None,
    };
    known.insert(id.into(), entry(pretty(id)));
    if step["corrects"].is_string() {
        let was = entry(format!("{}, before the correction", pretty(id)));
        known.insert(format!("{id}.was"), was);
    }
}

/// What the step does, in a line of the outline.
pub(crate) fn sentence(step: &Value) -> String {
    let words = through(step, "prompt");
    match (step["corrects"].is_string(), words.is_empty()) {
        (true, _) if backs(step) => {
            let what = pretty(through(step, "corrects"));
            format!("Take back the last correction of {what}")
        }
        (true, _) => format!("Correct {}", pretty(through(step, "corrects"))),
        (false, true) => "Write down what happened at the table".into(),
        (false, false) => words.into(),
    }
}

impl Editor<'_> {
    /// Every result that some step in the book writes down for the first time.
    fn written_down(&self, step: &Value) -> Vec<(String, String, Value)> {
        let mut found: Vec<(String, String, Value)> = vec![];
        for procedure in self.definitions("procedures") {
            for first in table_talk::writers(&procedure["steps"]) {
                let id = through(first, "as");
                if id.is_empty() || first["as"] == step["as"] || found.iter().any(|r| r.0 == id) {
                    continue;
                }
                found.push((id.into(), format!("Correct {}", pretty(id)), first.clone()));
            }
        }
        found
    }

    pub(super) fn writing_down(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
        known: &Bindings,
    ) -> El {
        let at = site.key(key);
        let place = site.clone();
        let change = move |s: &mut Studio, value: Value| {
            place.edit(s, |step| {
                let Some(step) = step.as_object_mut() else {
                    return;
                };
                match value {
                    Value::Null => step.remove(key),
                    value => step.insert(key.into(), value),
                };
                mend(step);
            })
        };
        let pick = |rows: &[(String, String)], now: &str, put: fn(&str) -> Value| {
            chooser(self.s, self.k, &at, label, rows, now, move |s, id| {
                change(s, put(id))
            })
        };
        match key {
            "corrects" => {
                let found = self.written_down(step);
                let mut rows = choices(&[("", "To write down a new result")]);
                rows.extend(found.iter().map(|row| (row.0.clone(), row.1.clone())));
                let place = site.clone();
                let now = through(step, "corrects");
                chooser(self.s, self.k, &at, label, &rows, now, move |s, id| {
                    let first = found.iter().find(|row| row.0 == id);
                    let first = first.map(|row| row.2.clone());
                    place.edit(s, |step| {
                        let Some(step) = step.as_object_mut() else {
                            return;
                        };
                        let Some(first) = first else {
                            for key in ["corrects", "takes_back", "whose"] {
                                step.remove(key);
                            }
                            return;
                        };
                        // A correction asks for the same thing once more.
                        for key in ["prompt", "type", "unit", "range", "label"] {
                            match &first[key] {
                                Value::Null => step.remove(key),
                                value => step.insert(key.into(), value.clone()),
                            };
                        }
                        step.insert("corrects".into(), first["as"].clone());
                    })
                })
            }
            "whose" => {
                let rows = choices(&[
                    ("", "The acting player's"),
                    ("target", "That of whoever this is aimed at"),
                ]);
                pick(&rows, through(step, "whose"), some_id)
            }
            "shown" => {
                let rows = choices(&[
                    ("", "Everyone at the table"),
                    (
                        "asked",
                        "Only those who write, object or settle it, and the GM",
                    ),
                ]);
                pick(&rows, through(step, "shown"), some_id)
            }
            "type" => pick(&choices(KINDS), kind(step), |id| json!(id)),
            "by" => pick(&choices(WRITERS), through(&step["by"], "who"), asked),
            "agree" => {
                let mut rows = choices(&[("", "Nobody: it counts as written")]);
                rows.extend(choices(&WRITERS[1..]));
                pick(&rows, through(&step["agree"], "who"), asked)
            }
            "judge" => {
                let otherwise = match step["corrects"].is_string() {
                    true => "The old result stays",
                    false => "They look again",
                };
                let mut rows = choices(&[("", otherwise)]);
                for (id, who) in JUDGES {
                    let words = format!("{who} decides");
                    rows.push(((*id).to_string(), words));
                }
                pick(&rows, through(step, "judge"), |id| match id {
                    "" => Value::Null,
                    id => json!(id),
                })
            }
            _ => {
                let at = site.child("range");
                let end = |side: &'static str, title: &str, usual: i64| {
                    let node = &step["range"][side];
                    self.expression(&at, side, title, node, known, "number", usual)
                };
                column()
                    .key(site.key("range"))
                    .child(end("from", "The lowest it can be", 0))
                    .child(end("to", "The highest it can be", 100))
            }
        }
    }
}

/// What the others learn about a message.
const SEEN: &[(&str, &str)] = &[("that", "That it was sent"), ("nothing", "Nothing")];

/// Whether an answer can go to some players only. It comes from one player then.
pub(super) fn can_tell(step: &Value) -> bool {
    !turns::together(step) && step["participant"] != "gm" && step["sealed"].is_null()
}

/// Keep a message in step with who sends it and how.
pub(super) fn mend_tell(step: &mut serde_json::Map<String, Value>) {
    let now = Value::Object(step.clone());
    if !can_tell(&now) {
        step.remove("tell");
    } else if !now["write"].is_i64() {
        if let Some(tell) = step.get_mut("tell").and_then(Value::as_object_mut) {
            tell.remove("most");
            tell.remove("never");
        }
    }
}

impl Editor<'_> {
    /// Who hears the answer to a question, and what it may not say.
    pub(super) fn who_hears(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let tell = &step["tell"];
        let mut rows = choices(&[("", "Everyone")]);
        // The GM has no seat that a message could go to. The GM reads them all.
        let seats = WRITERS[1..].iter().filter(|(id, _)| *id != table_talk::GM);
        rows.extend(seats.map(|(id, who)| {
            let who = who.replacen(
                |first: char| first.is_uppercase(),
                &who[..1].to_lowercase(),
                1,
            );
            (id.to_string(), format!("Only {who}"))
        }));
        let place = site.clone();
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("tell"),
            label,
            &rows,
            through(tell, "who"),
            move |s, who| {
                place.edit(s, |step| {
                    if who.is_empty() {
                        step.as_object_mut().map(|step| step.remove("tell"));
                    } else if step["tell"].is_object() {
                        step["tell"]["who"] = json!(who);
                    } else {
                        step["tell"] = json!({ "who": who });
                    }
                })
            },
        ));
        if !tell.is_object() {
            return panel;
        }
        let at = site.child("tell");
        let place = at.clone();
        panel = panel.child(chooser(
            self.s,
            self.k,
            &at.key("seen"),
            "What the others learn",
            &choices(SEEN),
            tell["seen"].as_str().unwrap_or("that"),
            move |s, seen| {
                let seen = (seen == "nothing").then(|| json!(seen));
                place.put(s, "seen", seen.unwrap_or_default())
            },
        ));
        if !step["write"].is_i64() {
            return panel;
        }
        let place = at.clone();
        panel = panel.child(pickers::number_opt(
            self.k,
            self.s,
            &at.key("most"),
            "Most words",
            tell["most"].as_i64(),
            1..=99,
            true,
            move |s, n| place.put(s, "most", n.map_or(Value::Null, |n| json!(n))),
        ));
        let listed: Vec<Value> = tell["never"].as_array().cloned().unwrap_or_default();
        let (words, kept): (Vec<Value>, Vec<Value>) =
            listed.into_iter().partition(Value::is_string);
        let shown: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
        let (place, others) = (at.clone(), kept.clone());
        panel = panel.child(self.words(
            &at.key("never"),
            "Words they may not use, with commas between",
            &shown.join(", "),
            move |s, words| {
                let words = words
                    .split(',')
                    .map(str::trim)
                    .filter(|word| !word.is_empty());
                let all = words
                    .map(|word| json!(word))
                    .chain(others.clone())
                    .collect();
                place.put(s, "never", some_rows(all))
            },
        ));
        // A word that an earlier step keeps, such as the one they have to guess.
        let mut secret = choices(&[("", "Nothing else")]);
        let texts = known.iter().filter(|(_, item)| item.kind == "text");
        secret.extend(texts.map(|(id, item)| (id.clone(), item.label.clone())));
        let now = kept
            .first()
            .map_or("", |row| through(row, "ref"))
            .to_owned();
        if secret.len() > 1 || !now.is_empty() {
            let place = at.clone();
            panel = panel.child(chooser(
                self.s,
                self.k,
                &at.key("secret"),
                "They may also not say",
                &secret,
                &now,
                move |s, id| {
                    let secret = (!id.is_empty()).then(|| json!({ "ref": id }));
                    place.put(
                        s,
                        "never",
                        some_rows(words.iter().cloned().chain(secret).collect()),
                    )
                },
            ));
        }
        panel
    }
}

fn some_id(id: &str) -> Value {
    match id {
        "" => Value::Null,
        id => json!(id),
    }
}

fn some_rows(rows: Vec<Value>) -> Value {
    match rows.is_empty() {
        true => Value::Null,
        false => json!(rows),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_keeps_only_what_it_can_use() {
        let mut step = fresh("throw");
        assert!(table_talk::faults(&step, &[]).is_empty(), "{step}");
        let row = step.as_object_mut().unwrap();
        row.insert("agree".into(), json!({"who": "others"}));
        row.insert("judge".into(), json!("gm"));
        row.insert("unit".into(), json!("cm"));
        row.insert("type".into(), json!("boolean"));
        mend(row);
        let now = Value::Object(row.clone());
        assert!(now["range"].is_null() && now["unit"].is_null(), "{now}");
        assert_eq!(now["judge"], "gm");
        row.remove("agree");
        row.insert("type".into(), json!("number"));
        mend(row);
        let now = Value::Object(row.clone());
        assert!(now["judge"].is_null() && now["range"].is_object(), "{now}");
        assert!(table_talk::faults(&now, &[]).is_empty(), "{now}");
    }
}
