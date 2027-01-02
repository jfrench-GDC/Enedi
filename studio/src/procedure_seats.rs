//! How long a question stays open, and what happens when nobody answers in time.
//!
//! An author turns a time limit on, says where the time comes from and which
//! answer stands when it is over. The rest has a sensible value and waits behind
//! one button. This file draws those choices and writes the `time` field.
use super::*;
use enedi_core::{seats, timers};

const FROM: &[(&str, &str)] = &[
    ("limit", "The same for every question"),
    ("bank", "Each player’s own balance, which runs down"),
];
const AWAY: &[(&str, &str)] = &[("wait", "The clock waits"), ("run", "The clock runs on")];
const PAUSE: &[(&str, &str)] = &[
    ("gm", "Only the GM"),
    ("anyone", "Anyone at the table"),
    ("nobody", "Nobody"),
];
const ENDS: &[(&str, &str)] = &[
    ("all", "When everyone has answered"),
    ("first", "As soon as enough players have answered"),
];
/// What a written answer says when nobody wrote one.
const NO_WORDS: &str = "Nothing";

fn several(step: &Value) -> bool {
    seats::several(through(&step["ask"], "who"))
}

/// Whether a question can have a clock. The GM's own questions have none.
pub(super) fn can_be_timed(step: &Value) -> bool {
    step["participant"] != "gm" && step["participants"].is_null()
}

/// The answers that are there whoever is asked, so that one can stand for them.
fn standing(step: &Value) -> Vec<(String, String)> {
    let rows = step["options"].as_array().into_iter().flatten();
    rows.filter(|row| row["each"].is_null() && row["when"].is_null())
        .filter_map(|row| {
            let id = row["id"].as_str()?;
            Some((id.into(), row["label"].as_str().unwrap_or(id).into()))
        })
        .collect()
}

/// What stands for a player whose time is over, until the author says.
fn usual(step: &Value) -> Value {
    if several(step) {
        Value::Null
    } else if step["write"].is_i64() {
        json!(NO_WORDS)
    } else if step["sealed"]["amount"].is_object() {
        json!(0)
    } else {
        // The last answer is mostly the one that refuses.
        standing(step)
            .pop()
            .map_or(Value::Null, |(id, _)| json!(id))
    }
}

/// Keep the clock of a question, and who hears its answer, in step with who is
/// asked and what they can say.
pub(super) fn mend(step: &mut serde_json::Map<String, Value>) {
    talk::mend_tell(step);
    let mut now = Value::Object(step.clone());
    if !now["time"].is_object() {
        return;
    }
    if !can_be_timed(&now) {
        step.remove("time");
        return;
    }
    let wrong = |now: &Value, field: &str| {
        let faults = timers::faults(now);
        faults.iter().any(|(at, _)| at == field)
    };
    if wrong(&now, "time.first") {
        now["time"].as_object_mut().map(|time| time.remove("first"));
    }
    if wrong(&now, "time.out") {
        let out = usual(&now);
        put(&mut now["time"], "out", out);
    }
    step.insert("time".into(), now["time"].take());
}

fn put(time: &mut Value, key: &str, value: Value) {
    let Some(time) = time.as_object_mut() else {
        return;
    };
    match value {
        Value::Null => time.remove(key),
        value => time.insert(key.into(), value),
    };
}

/// What later steps can read about how long an answer took.
pub(super) fn bind_time(step: &Value, known: &mut Bindings) {
    let id = through(step, "as");
    if !timers::timed(step) || several(step) || !step["sealed"].is_null() || id.is_empty() {
        return;
    }
    known.extend(times(id));
}

/// The two values about time that an answer leaves.
pub(super) fn times(id: &str) -> [(String, Binding); 2] {
    [
        ("seconds", "seconds it took", "number"),
        ("late", "time ran out", "boolean"),
    ]
    .map(|(part, words, kind)| {
        let label = format!("{}, {words}", pretty(id));
        let capture = None;
        (
            format!("{id}.{part}"),
            Binding {
                label,
                kind,
                capture,
            },
        )
    })
}

impl Editor<'_> {
    /// Whether a question has a clock, and what the clock does.
    pub(super) fn time_to_answer(&self, site: &Site, step: &Value, known: &Bindings) -> El {
        let on = step["time"].is_object();
        let place = site.clone();
        let mut panel = column().child(pickers::switch(
            self.k,
            "Give them a time limit",
            &site.key("time"),
            on,
            move |s| {
                place.edit(s, |step| {
                    let Some(step) = step.as_object_mut() else {
                        return;
                    };
                    if on {
                        step.remove("time");
                    } else {
                        step.insert("time".into(), json!({"limit": literal("number", 30)}));
                        mend(step);
                    }
                })
            },
        ));
        if !on {
            return panel;
        }
        let at = site.child("time");
        let time = &step["time"];
        let banked = time["bank"].is_string();
        let held: Vec<(String, String)> = self
            .definitions("resources")
            .filter(|row| row["owner"] != "shared")
            .map(|row| (pid(row), label_of(row)))
            .collect();
        if banked || !held.is_empty() {
            let (place, first) = (at.clone(), held.first().cloned());
            panel = panel.child(chooser(
                self.s,
                self.k,
                &at.key("from"),
                "How much time",
                &choices(FROM),
                if banked { "bank" } else { "limit" },
                move |s, from| {
                    let Some((first, _)) = first.clone().filter(|_| (from == "bank") != banked)
                    else {
                        return;
                    };
                    place.edit(s, |time| {
                        let own = from == "bank";
                        let limit = (!own).then(|| literal("number", 30));
                        put(time, "limit", limit.unwrap_or_default());
                        put(time, "bank", if own { json!(first) } else { Value::Null });
                    })
                },
            ));
        }
        panel = if banked {
            let place = at.clone();
            panel.child(chooser(
                self.s,
                self.k,
                &at.key("bank"),
                "The balance that holds their seconds",
                &held,
                through(time, "bank"),
                move |s, id| place.put(s, "bank", json!(id)),
            ))
        } else {
            let limit = &time["limit"];
            panel.child(self.expression(
                &at,
                "limit",
                "Seconds to answer",
                limit,
                known,
                "number",
                30,
            ))
        };
        panel = panel.child(self.when_time_is_up(&at, step));
        let key = at.key("more");
        let open = self
            .s
            .drafts
            .get(&key)
            .is_some_and(|draft| draft.text == "open");
        let menu = key.clone();
        panel = panel.child(press(
            self.k,
            "More about this clock…",
            key,
            open,
            move |s| {
                remember(s, &menu, if open { "" } else { "open" });
            },
        ));
        if open {
            panel = panel.child(self.clock_details(&at, step));
        }
        panel
    }

    /// Which answer stands for a player whose time is over.
    fn when_time_is_up(&self, at: &Site, step: &Value) -> El {
        let out = &step["time"]["out"];
        let sits = several(step).then(|| (String::new(), "They sit this one out".to_string()));
        let place = at.clone();
        if step["write"].is_i64() || step["sealed"]["amount"].is_object() {
            let words = step["write"].is_i64();
            let own = move |some: bool| match (some, words) {
                (false, _) => Value::Null,
                (true, true) => json!(NO_WORDS),
                (true, false) => json!(0),
            };
            let mut panel = column();
            if let Some(sits) = sits {
                let some = ("some".into(), "An answer you choose stands".into());
                panel = panel.child(chooser(
                    self.s,
                    self.k,
                    &at.key("out"),
                    "When time runs out",
                    &[sits, some],
                    if out.is_null() { "" } else { "some" },
                    move |s, pick| place.put(s, "out", own(!pick.is_empty())),
                ));
                if out.is_null() {
                    return panel;
                }
            }
            let (place, title) = (at.clone(), "The answer when time runs out");
            return panel.child(match words {
                true => self.words(&at.key("out-words"), title, out.as_str().unwrap_or(""), {
                    move |s, words| place.put(s, "out", json!(words))
                }),
                false => pickers::number(
                    self.k,
                    self.s,
                    &at.key("out-number"),
                    title,
                    out.as_i64().unwrap_or(0),
                    -999..=999,
                    move |s, n| place.put(s, "out", json!(n)),
                ),
            });
        }
        let mut answers: Vec<(String, String)> = sits.into_iter().collect();
        answers.extend(standing(step));
        if answers.is_empty() {
            return shell::prose(
                self.k,
                "Add an answer that is always there. It stands when time runs out.",
            )
            .key(at.key("out"));
        }
        chooser(
            self.s,
            self.k,
            &at.key("out"),
            "When time runs out",
            &answers,
            out.as_str().unwrap_or(""),
            move |s, id| {
                let id = Some(id).filter(|id| !id.is_empty());
                place.put(s, "out", id.map_or(Value::Null, |id| json!(id)))
            },
        )
    }

    /// A race, a lost connection, and who may stop the clock.
    fn clock_details(&self, at: &Site, step: &Value) -> El {
        let time = &step["time"];
        let mut panel = column();
        if several(step) {
            let first = time["first"].as_i64();
            let place = at.clone();
            panel = panel.child(chooser(
                self.s,
                self.k,
                &at.key("ends"),
                "Play goes on",
                &choices(ENDS),
                if first.is_some() { "first" } else { "all" },
                move |s, pick| {
                    let first = (pick == "first").then(|| json!(1));
                    place.put(s, "first", first.unwrap_or_default())
                },
            ));
            if let Some(first) = first {
                let place = at.clone();
                panel = panel.child(pickers::number(
                    self.k,
                    self.s,
                    &at.key("first"),
                    "How many answers end it",
                    first,
                    1..=20,
                    move |s, n| place.put(s, "first", json!(n)),
                ));
            }
        }
        for (key, title, rows) in [
            ("away", "If a player drops out", AWAY),
            ("pause", "Who may stop the clock", PAUSE),
        ] {
            let place = at.clone();
            let usual = rows[0].0;
            panel = panel.child(chooser(
                self.s,
                self.k,
                &at.key(key),
                title,
                &choices(rows),
                time[key].as_str().unwrap_or(usual),
                move |s, pick| {
                    let pick = Some(pick).filter(|pick| *pick != usual);
                    place.put(s, key, pick.map_or(Value::Null, |pick| json!(pick)))
                },
            ));
        }
        let place = at.clone();
        panel.child(pickers::number(
            self.k,
            self.s,
            &at.key("grace"),
            "Extra seconds for a slow connection",
            time["grace"].as_i64().unwrap_or(0),
            0..=timers::MOST_GRACE,
            move |s, n| place.put(s, "grace", if n == 0 { Value::Null } else { json!(n) }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clock_follows_who_is_asked_and_what_they_can_say() {
        let mut step = json!({"op": "choice", "as": "bid", "type": "boolean",
            "prompt": "Accept or refuse?", "time": {"limit": {"lit": 30}},
            "options": [{"id": "accept", "label": "Accept", "value": true},
                        {"id": "refuse", "label": "Refuse", "value": false}]});
        let row = step.as_object_mut().unwrap();
        let out = |row: &serde_json::Map<String, Value>| {
            let now = Value::Object(row.clone());
            assert!(timers::faults(&now).is_empty(), "{now}");
            now["time"]["out"].clone()
        };
        mend(row);
        assert_eq!(out(row), "refuse");
        fields::answer_with(row, "text", "");
        mend(row);
        assert_eq!(out(row), NO_WORDS);
        fields::answer_with(row, "boolean", "");
        row.insert("ask".into(), json!({"who": "everyone"}));
        row["time"] = json!({"limit": {"lit": 9}, "first": 1});
        mend(row);
        assert_eq!(out(row), Value::Null);
        row.insert("ask".into(), json!({"who": "next"}));
        mend(row);
        assert_eq!(out(row), "refuse");
        assert!(row["time"]["first"].is_null());
        row.remove("ask");
        row.insert("participant".into(), json!("gm"));
        mend(row);
        assert!(!row.contains_key("time"));
    }
}
