//! The controls for paying one way out of several, and for pots that several
//! characters pay into.
use super::*;
use enedi_core::contests;
use enedi_core::payments;
use fields::{Entry, Input};

const NONE: &[(&str, &str)] = &[
    ("refuse", "Refuse the action"),
    ("skip", "Go on without being paid"),
];
const DOES: &[(&str, &str)] = &[
    ("add", "Put something in"),
    ("take_back", "Take the player's own share back out"),
    ("return", "Give everyone their share back"),
    ("lock", "Lock it, so nobody changes it"),
    ("settle", "Settle it, which empties it"),
];
const EXTRA: &[(&str, &str)] = &[
    ("spend", "It is spent too"),
    ("return", "It goes back to whoever put in the most"),
];
const PAID_TO: &[(&str, &str)] = &[
    ("", "Nobody, it is spent"),
    ("self", "The acting character"),
    ("other", "Whoever this is aimed at"),
];

pub(super) fn entries(op: &str) -> &'static [Entry] {
    const fn special(key: &'static str, label: &'static str) -> Entry {
        Entry {
            key,
            label,
            input: Input::Special,
        }
    }
    static PAY: [Entry; 6] = [
        Entry {
            key: "prompt",
            label: "Question",
            input: Input::Words,
        },
        special("ask", "Who pays"),
        special("ways", "Ways to pay"),
        Entry {
            key: "may",
            label: "They may decline",
            input: Input::Flag(false),
        },
        Entry {
            key: "none",
            label: "If no way can be paid",
            input: Input::First(NONE),
        },
        Entry {
            key: "as",
            label: "Name of the payment",
            input: Input::Name,
        },
    ];
    static POT: [Entry; 7] = [
        special("pot", "Which pot"),
        Entry {
            key: "do",
            label: "What happens to it",
            input: Input::One(DOES),
        },
        special("resource", "What goes in"),
        special("amount", "How much"),
        special("costs", "What it has to hold"),
        Entry {
            key: "extra",
            label: "If it holds more than that",
            input: Input::First(EXTRA),
        },
        special("target", "Who it is paid to"),
    ];
    match op {
        "pay" => &PAY,
        "pot" => &POT,
        _ => &[],
    }
}

pub(super) fn matters(step: &Value, key: &str) -> bool {
    let does = through(step, "do");
    match key {
        "resource" | "amount" => does == "add",
        "costs" | "target" => does == "settle",
        "extra" => does == "settle" && !step["costs"].is_null(),
        _ => true,
    }
}

pub(super) fn cost(resource: &str) -> Value {
    json!({"resource": resource, "amount": literal("number", 1)})
}

pub(super) fn fresh(op: &str, name: &str, resource: &str, pot: &str) -> Option<Value> {
    Some(match op {
        "pay" => json!({"op":"pay", "as":name, "prompt":"How do you pay?",
            "ways":[{"id":"way-1", "label":"Way 1", "costs":[cost(resource)]}]}),
        "pot" => json!({"op":"pot", "pot":pot, "do":"add", "resource":resource,
            "amount":literal("number", 1)}),
        _ => return None,
    })
}

/// A payment leaves which way was paid, for the rules that ask for a result.
pub(super) fn bind(step: &Value, known: &mut Bindings) {
    let name = through(step, "as");
    if step["op"] == "pay" && !name.is_empty() {
        let label = step["label"].as_str().map(str::to_owned);
        known.insert(
            contests::ledger(name),
            Binding {
                label: label.unwrap_or_else(|| pretty(name)),
                kind: "grade",
                capture: None,
            },
        );
    }
}

/// Each way a payment can end, by the name its author gave it.
pub(super) fn ways(step: &Value) -> Vec<(String, String)> {
    let rows = step["ways"].as_array().into_iter().flatten();
    let mut rows: Vec<_> = rows
        .map(|way| (pid(way), format!("paid: {}", label_of(way))))
        .collect();
    rows.push((payments::UNPAID.into(), "not paid".into()));
    rows
}

/// The name of something new in a list.
pub(super) fn new_id(rows: &[Value], stem: &str) -> String {
    (1..)
        .map(|n| format!("{stem}-{n}"))
        .find(|id| rows.iter().all(|row| row["id"] != id.as_str()))
        .unwrap_or_default()
}

/// Give the book a pot, and hand back its name.
fn new_pot(doc: &mut serde_json::Map<String, Value>) -> String {
    let mut rows = doc.get("pots").and_then(Value::as_array).cloned();
    let rows = rows.get_or_insert_default();
    let id = new_id(rows, "pot");
    rows.push(json!({"id": id, "label": pretty(&id)}));
    doc.insert("pots".into(), json!(rows));
    id
}

impl Editor<'_> {
    pub(super) fn named(&self, group: &str) -> Vec<(String, String)> {
        let rows = self.definitions(group);
        rows.map(|row| (pid(row), label_of(row))).collect()
    }

    /// A list of costs, each with its own worked out amount.
    pub(super) fn costs(&self, site: &Site, costs: &Value, known: &Bindings) -> El {
        let resources = self.named("resources");
        // The same list says what somebody uses up or gets, which is no price.
        let (what, remove, add) = match site.path.rsplit('/').next() {
            Some("takes" | "gives") => ("What", "Remove this one", "Add another"),
            _ => ("Costs", "Remove this cost", "Add a cost"),
        };
        let mut panel = column();
        for (i, row) in costs.as_array().into_iter().flatten().enumerate() {
            let at = site.child(i);
            let (place, all) = (at.clone(), site.clone());
            panel = panel
                .child(chooser(
                    self.s,
                    self.k,
                    &at.key("resource"),
                    what,
                    &resources,
                    through(row, "resource"),
                    move |s, id| place.put(s, "resource", json!(id)),
                ))
                .child(self.expression(
                    &at,
                    "amount",
                    "How much",
                    &row["amount"],
                    known,
                    "number",
                    1,
                ))
                .child(press(self.k, remove, at.key("remove"), false, move |s| {
                    all.drop_row(s, i)
                }));
        }
        let first = resources.first().map(|(id, _)| id.clone());
        let Some(first) = first else {
            return panel.child(shell::prose(
                self.k,
                "No numbers to pay with yet. Add one on the Tracks tab.",
            ));
        };
        let all = site.clone();
        panel.child(press(self.k, add, site.key("add"), false, move |s| {
            all.edit(s, |rows| {
                if let Some(rows) = rows.as_array_mut() {
                    rows.push(cost(&first));
                }
            })
        }))
    }

    /// The bundles a player chooses between.
    fn ways(&self, site: &Site, step: &Value, known: &Bindings) -> El {
        let list = site.child("ways");
        let rows = step["ways"].as_array().cloned().unwrap_or_default();
        let mut panel = column()
            .child(shell::kicker(self.k, "Ways to pay"))
            .child(shell::prose(
                self.k,
                "The player chooses between the ways they can afford. With only one, it is paid without asking.",
            ));
        for (i, way) in rows.iter().enumerate() {
            let at = list.child(i);
            let (place, all) = (at.clone(), list.clone());
            panel = panel
                .child(self.words(
                    &at.key("label"),
                    "Name of this way",
                    through(way, "label"),
                    move |s, words| place.put(s, "label", json!(words)),
                ))
                .child(self.costs(&at.child("costs"), &way["costs"], known))
                .child(self.maybe(
                    &at,
                    way,
                    "when",
                    "Offer this way only when",
                    known,
                    literal("boolean", 1),
                ))
                .child(press(
                    self.k,
                    "Remove this way",
                    at.key("remove"),
                    false,
                    move |s| all.drop_row(s, i),
                ));
        }
        let id = new_id(&rows, "way");
        let resource = self.named("resources").into_iter().next();
        let resource = resource.map(|(id, _)| id).unwrap_or_default();
        let place = site.clone();
        panel.child(press(
            self.k,
            "Add a way to pay",
            site.key("ways"),
            false,
            move |s| {
                let way = json!({"id": id, "label": pretty(&id), "costs": [cost(&resource)]});
                place.push(s, "ways", way);
            },
        ))
    }

    /// Which pot a step is about. A new one is made and named right here.
    fn which_pot(&self, site: &Site, step: &Value) -> El {
        let pots = self.named("pots");
        let now = through(step, "pot").to_owned();
        let place = site.clone();
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("pot"),
            "Which pot",
            &pots,
            &now,
            move |s, id| place.put(s, "pot", json!(id)),
        ));
        if let Some((_, label)) = pots.iter().find(|(id, _)| *id == now) {
            let id = now.clone();
            panel = panel.child(self.words(
                &site.key("pot-name"),
                "Name of this pot",
                label,
                move |s, words| {
                    let mut doc = document_map(s);
                    let rows = doc.get_mut("pots").and_then(Value::as_array_mut);
                    let row =
                        rows.and_then(|rows| rows.iter_mut().find(|row| row["id"] == id.as_str()));
                    if let Some(row) = row.filter(|_| s.book_editable()) {
                        row["label"] = json!(words);
                        snapshot(s);
                        save_document(s, doc);
                    }
                },
            ));
        }
        let place = site.clone();
        panel.child(press(
            self.k,
            "Make a new pot",
            site.key("pot-new"),
            false,
            move |s| {
                if !s.book_editable() {
                    return;
                }
                let mut doc = document_map(s);
                let id = new_pot(&mut doc);
                snapshot(s);
                save_document(s, doc);
                place.put(s, "pot", json!(id));
            },
        ))
    }

    pub(super) fn paying(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
        known: &Bindings,
    ) -> El {
        match key {
            "ask" => self.who_picks(site, step, label, known),
            "ways" => self.ways(site, step, known),
            "pot" => self.which_pot(site, step),
            "amount" => self
                .expression(site, key, label, &step[key], known, "number", 1)
                .key(site.key(key)),
            "costs" if step[key].is_null() => {
                let place = site.clone();
                press(
                    self.k,
                    "Settle only when it holds enough…",
                    site.key(key),
                    false,
                    move |s| place.put(s, "costs", json!([])),
                )
            }
            "costs" => {
                let place = site.clone();
                column()
                    .child(shell::kicker(self.k, label))
                    .child(self.costs(&site.child(key), &step[key], known))
                    .child(press(
                        self.k,
                        "Settle whatever it holds",
                        site.key(key),
                        false,
                        move |s| {
                            place.put(s, "extra", Value::Null);
                            place.put(s, "costs", Value::Null);
                        },
                    ))
            }
            _ => {
                let rows = match key {
                    "resource" => self.named("resources"),
                    _ => choices(PAID_TO),
                };
                let place = site.clone();
                chooser(
                    self.s,
                    self.k,
                    &site.key(key),
                    label,
                    &rows,
                    through(step, key),
                    move |s, id| {
                        let next = if id.is_empty() {
                            Value::Null
                        } else {
                            json!(id)
                        };
                        place.put(s, key, next);
                    },
                )
            }
        }
    }

    /// Everything a rule can read from the book's pots.
    fn pot_readings(&self, kind: &str) -> Vec<(String, String, Value)> {
        let mut rows = vec![];
        for (id, label) in self.named("pots") {
            if kind == "boolean" {
                let node = json!({"pot": id, "locked": true});
                rows.push((format!("{id}/locked"), format!("{label} is locked"), node));
                continue;
            }
            for (resource, name) in self.named("resources") {
                let node = json!({"pot": id, "resource": resource});
                let own = json!({"pot": id, "resource": resource, "of": "own"});
                rows.push((
                    format!("{id}/{resource}"),
                    format!("{name} in {label}"),
                    node,
                ));
                let words = format!("The player's own {name} in {label}");
                rows.push((format!("{id}/{resource}/own"), words, own));
            }
        }
        rows
    }

    pub(super) fn first_pot(&self, kind: &str) -> Option<Value> {
        self.pot_readings(kind).into_iter().next().map(|row| row.2)
    }

    pub(super) fn of_pot(
        &self,
        site: &Site,
        node: &Value,
        kind: &str,
        store: impl Fn(&mut Studio, Value) + Clone + 'static,
    ) -> El {
        let rows = self.pot_readings(kind);
        let listed: Vec<_> = (rows.iter())
            .map(|(key, label, _)| (key.clone(), label.clone()))
            .collect();
        let now = rows.iter().find(|(_, _, held)| held == node);
        let now = now.map_or(String::new(), |(key, _, _)| key.clone());
        chooser(
            self.s,
            self.k,
            &site.key("pot"),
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
