//! Trades, and calling in what was promised, as an author sets them up.
use super::*;
use enedi_core::agreements;

const PARTNERS: &[(&str, &str)] = &[
    ("target", "The character this action is aimed at"),
    ("next", "The next player round the table"),
    ("previous", "The player before"),
    ("others", "Every other player, up to three"),
];
const LATER: &[(&str, &str)] = &[
    ("", "Nothing can wait"),
    ("promise", "Players can promise it"),
    ("deposit", "Players put it down now"),
];

fn owned(row: &Value) -> bool {
    row["owner"] == "personal" && row["each"] != true
}

/// A new trade about the first things each player has, where there are any.
pub(super) fn trade(name: &str, doc: &serde_json::Map<String, Value>) -> Option<Value> {
    let rows = doc.get("resources").and_then(Value::as_array)?;
    let goods: Vec<String> = rows
        .iter()
        .filter(|row| owned(row))
        .take(2)
        .map(pid)
        .collect();
    (!goods.is_empty()).then(|| {
        json!({"op": "trade", "as": name, "prompt": "Make an offer",
            "ask": {"who": "next"}, "goods": goods})
    })
}

/// What later steps can read once a trade is over.
pub(super) fn bind_result(step: &Value, known: &mut Bindings) {
    let id = through(step, "as");
    if !id.is_empty() {
        known.insert(
            id.into(),
            entry(format!("{}, agreed", pretty(id)), "boolean"),
        );
    }
}

fn entry(label: String, kind: &'static str) -> Binding {
    Binding {
        label,
        kind,
        capture: None,
    }
}

/// How the sides of a trade or of a broken promise are named for later steps.
pub(super) fn results(step: &Value) -> Option<Vec<(&'static str, &'static str)>> {
    match through(step, "op") {
        "trade" => Some(vec![
            (agreements::SIGNED, "Everyone who agreed"),
            (agreements::REFUSED, "Whoever said no deal"),
        ]),
        "collect" => Some(vec![
            (agreements::OWED, "Whoever is owed"),
            (agreements::OWES, "Whoever owes"),
        ]),
        _ => None,
    }
}

impl Editor<'_> {
    /// Every trade in the book where something can be given later.
    pub(super) fn owing(&self) -> Vec<Value> {
        let mut found = vec![];
        for procedure in self.definitions("procedures") {
            let steps = procedure["steps"].as_array().map(Vec::as_slice);
            all_steps(steps.unwrap_or_default(), &mut |step| {
                if step["op"] == "trade" && step["later"].is_string() {
                    found.push(step.clone());
                }
            });
        }
        found
    }

    /// Who trades with whoever acts.
    pub(super) fn partners(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let at = site.child("ask");
        let (ask, place) = (&step["ask"], at.clone());
        let panel = column().key(site.key("ask")).child(chooser(
            self.s,
            self.k,
            &at.key("who"),
            label,
            &choices(PARTNERS),
            ask["who"].as_str().unwrap_or("next"),
            move |s, who| place.put(s, "who", json!(who)),
        ));
        panel.child(self.only_when(
            &at,
            ask,
            "Let only some players trade…",
            "Let any of them trade",
            known,
        ))
    }

    /// What can change hands: a switch for each value players have.
    pub(super) fn goods(&self, site: &Site, step: &Value, label: &str) -> El {
        let now: Vec<String> = step["goods"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_str().map(str::to_owned))
            .collect();
        let mut panel = column()
            .key(site.key("goods"))
            .child(shell::prose(self.k, label));
        for row in self.definitions("resources").filter(|row| owned(row)) {
            let id = pid(row);
            let on = now.contains(&id);
            let mut next = now.clone();
            if on {
                next.retain(|other| *other != id);
            } else {
                next.push(id.clone());
            }
            let place = site.clone();
            panel = panel.child(pickers::switch(
                self.k,
                &label_of(row),
                &site.key(&format!("goods/{id}")),
                on,
                move |s| place.put(s, "goods", json!(next)),
            ));
        }
        panel
    }

    /// What can wait, how often they can answer with an offer of their own, and
    /// who hears the terms.
    pub(super) fn haggling(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let place = site.clone();
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("later"),
            label,
            &choices(LATER),
            through(step, "later"),
            move |s, how| {
                place.edit(s, |step| {
                    let Some(step) = step.as_object_mut() else {
                        return;
                    };
                    if how.is_empty() {
                        step.remove("later");
                        step.remove("due");
                    } else {
                        step.insert("later".into(), json!(how));
                    }
                })
            },
        ));
        if step["later"].is_string() {
            panel = panel
                .child(shell::prose(
                    self.k,
                    "Add “Call in promises” where the game settles what is owed, such as the start of a round. That can be in another action.",
                ))
                .child(self.maybe_number(
                    site,
                    step,
                    (
                        "due",
                        "Due when promises are called in for the time numbered",
                        "Let it wait longer…",
                        2,
                    ),
                    known,
                ));
        }
        let place = site.clone();
        panel
            .child(pickers::number(
                self.k,
                self.s,
                &site.key("rounds"),
                "Counter-offers allowed",
                step["rounds"].as_i64().unwrap_or(agreements::ROUNDS),
                0..=agreements::MOST_ROUNDS,
                move |s, n| place.put(s, "rounds", json!(n)),
            ))
            .child(self.on_or_off(
                site,
                step,
                "private",
                "Only the players who trade see the terms",
            ))
    }

    /// Which trade's promises a step calls in.
    pub(super) fn whose_promises(&self, site: &Site, step: &Value, label: &str) -> El {
        let found = self.owing();
        if found.is_empty() {
            return column().key(site.key("asked")).child(shell::prose(
                self.k,
                "No trade lets players promise something for later yet. Add a trade first, and let something wait.",
            ));
        }
        let rows: Vec<(String, String)> = found
            .iter()
            .map(|step| {
                let id = through(step, "as");
                (id.to_owned(), pretty(id))
            })
            .collect();
        let place = site.clone();
        chooser(
            self.s,
            self.k,
            &site.key("asked"),
            label,
            &rows,
            through(step, "asked"),
            move |s, id| place.put(s, "asked", json!(id)),
        )
    }

    fn inside_promise(&self, step: &Value, known: &Bindings) -> Bindings {
        let mut inside = known.clone();
        let name = through(step, "as");
        if !name.is_empty() {
            let label = format!("{}, how much is owed", pretty(name));
            inside.insert(name.into(), entry(label, "number"));
        }
        inside
    }

    /// When a promise still holds.
    pub(super) fn holds(&self, site: &Site, step: &Value, known: &Bindings) -> El {
        let inside = self.inside_promise(step, known);
        let place = site.clone();
        let panel = column().key(site.key("when"));
        if step["when"].is_null() {
            return panel.child(press(
                self.k,
                "Let promises hold only when…",
                site.key("when/add"),
                false,
                move |s| place.put(s, "when", literal("boolean", 1)),
            ));
        }
        panel
            .child(self.expression(
                site,
                "when",
                "A promise holds only when",
                &step["when"],
                &inside,
                "boolean",
                0,
            ))
            .child(press(
                self.k,
                "Let every promise hold",
                site.key("when/remove"),
                false,
                move |s| place.put(s, "when", Value::Null),
            ))
    }

    /// What happens to whoever cannot pay.
    pub(super) fn unpaid(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let inside = self.inside_promise(step, known);
        column()
            .child(self.on_or_off(site, step, "keep", "What is not paid stays owed"))
            .child(shell::prose(
                self.k,
                "These steps run once for each broken promise, as the player who made it. “The acting character” is that player.",
            ))
            .child(self.list(site, step, "steps", label, &inside))
    }
}

/// What these steps do, in a line of the outline.
pub(crate) fn sentence(step: &Value) -> String {
    if step["op"] == "collect" {
        let count = step["steps"].as_array().map_or(0, Vec::len);
        let steps = if count == 1 { "step" } else { "steps" };
        return match count {
            0 => "Call in promises".into(),
            _ => format!("Call in promises; for each broken one, do {count} {steps}"),
        };
    }
    match step["later"].as_str() {
        Some("promise") => "Trade, with promises for later".into(),
        Some(_) => "Trade, with deposits for later".into(),
        None => "Trade".into(),
    }
}
