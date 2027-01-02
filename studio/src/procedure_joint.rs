//! Choices that several players make in secret, and what happens with them.
//!
//! An author picks how each player answers, what the others see before the
//! reveal, and when the answers are shown. This file draws those choices and
//! writes the `sealed` field and the two steps that open what was sealed.
use super::*;
use enedi_core::commitments;

/// Whether the steps after a question can tell how long each answer took.
fn quick(asked: &Value) -> bool {
    enedi_core::timers::timed(asked) && !commitments::keeps(asked)
}

/// How one player answers a sealed question.
const GIVES: &[(&str, &str)] = &[
    ("one", "One of the answers"),
    ("list", "Several answers, in order"),
    ("number", "A number up to a limit"),
];
const TELLS: &[(&str, &str)] = &[("who", "Who has locked in"), ("nothing", "Nothing at all")];
const OPENS: &[(&str, &str)] = &[
    ("now", "Show them, and go on"),
    ("keep", "Keep them sealed for a later step"),
];
const WHOSE: &[(&str, &str)] = &[
    ("everyone", "Everyone's"),
    ("self", "Only the acting player's"),
];
const ORDERS: &[(&str, &str)] = &[
    ("seats", "As they sit, from whoever acts"),
    ("answer/high", "The highest answer first"),
    ("answer/low", "The lowest answer first"),
    ("time/high", "The quickest answer first"),
    ("time/low", "The slowest answer first"),
    ("by/high", "Whoever has the most of something first"),
    ("by/low", "Whoever has the least of something first"),
];

/// Whether all the players asked pick from one list. Sealed answers are worked
/// out for each of them.
pub(super) fn shares(step: &Value) -> bool {
    turns::together(step) && step["sealed"].is_null()
}

fn gives(step: &Value) -> &'static str {
    if step["sealed"]["amount"].is_object() {
        "number"
    } else if commitments::picks(step).0 > 1 {
        "list"
    } else {
        "one"
    }
}

/// Change what a player gives, and drop what the new kind has no use for.
pub(super) fn give(step: &mut serde_json::Map<String, Value>, kind: &str) {
    let Some(sealed) = step.get_mut("sealed").and_then(Value::as_object_mut) else {
        return;
    };
    for key in ["amount", "picks", "least", "repeat"] {
        sealed.remove(key);
    }
    match kind {
        "number" => {
            let limits = json!({"from": literal("number", 0), "to": literal("number", 10)});
            sealed.insert("amount".into(), limits);
            for key in ["options", "write", "name_as"] {
                step.remove(key);
            }
            if let Some(ask) = step.get_mut("ask").and_then(Value::as_object_mut) {
                ask.remove("none");
            }
            fields::answer_with(step, "number", "");
        }
        _ => {
            if kind == "list" {
                sealed.insert("picks".into(), json!(2));
            }
            let listed = step.get("options").is_some_and(Value::is_array);
            if !listed && (kind == "list" || step.get("write").is_none()) {
                // A number or a written answer leaves nothing to pick from.
                step.insert("type".into(), json!("text"));
                fields::answer_with(step, "boolean", "");
            }
        }
    }
}

/// What a question is called where an author chooses one.
fn title(step: &Value) -> String {
    let words = ["label", "prompt"]
        .into_iter()
        .filter_map(|key| step[key].as_str())
        .find(|words| !words.is_empty());
    words.map_or_else(|| pretty(through(step, "as")), str::to_owned)
}

fn kind_of(step: &Value) -> &'static str {
    match commitments::kind(step) {
        "number" => "number",
        "text" => "text",
        "card" => "card",
        "face" => "face",
        _ => "boolean",
    }
}

/// What later steps can read once a question's answers are in.
pub(super) fn bind_answers(step: &Value, known: &mut Bindings) {
    let id = through(step, "as");
    if commitments::keeps(step) {
        known.remove(id);
    } else if !id.is_empty() {
        known.insert(id.into(), entry(title(step), "answers"));
    }
}

fn entry(label: String, kind: &'static str) -> Binding {
    Binding {
        label,
        kind,
        capture: None,
    }
}

impl Editor<'_> {
    /// Every question in the book whose answers stay sealed.
    fn kept(&self) -> Vec<Value> {
        let mut found = vec![];
        for procedure in self.definitions("procedures") {
            let steps = procedure["steps"].as_array().map(Vec::as_slice);
            all_steps(steps.unwrap_or_default(), &mut |step| {
                if commitments::keeps(step) {
                    found.push(step.clone());
                }
            });
        }
        found
    }

    /// The questions whose answers these steps can read, as the steps before them
    /// left things.
    pub(super) fn questions(&self, known: &Bindings) -> Vec<Value> {
        let kept = self.kept();
        let mut found = vec![];
        let steps = self.proc["steps"].as_array().map(Vec::as_slice);
        all_steps(steps.unwrap_or_default(), &mut |step| {
            if step["op"] == "choice" && step["ask"].is_object() && !commitments::keeps(step) {
                found.push(step.clone());
            }
            // Answers that were kept can be read from where they are opened.
            if step["op"] == "unseal" {
                let opened = |asked: &&Value| asked["as"] == step["asked"];
                let asked = kept.iter().find(opened).cloned();
                found.extend(asked.filter(|asked| !found.contains(asked)));
            }
        });
        found.retain(|step| known.contains_key(through(step, "as")));
        found
    }

    /// The questions a step that goes through answers can name.
    fn readable(&self, known: &Bindings) -> Vec<Value> {
        let mut found = self.questions(known);
        for step in self.kept() {
            if !found.iter().any(|other| other["as"] == step["as"]) {
                found.push(step);
            }
        }
        found
    }

    fn asked_by(&self, step: &Value) -> Option<Value> {
        let doc = Value::Object(self.doc.clone());
        commitments::asked_by(&doc["procedures"], through(step, "asked")).cloned()
    }

    /// Point a new step at a question it can read.
    pub(super) fn aimed(&self, mut new: Value, known: &Bindings) -> Value {
        let found = match through(&new, "op") {
            "each_answer" => self.readable(known),
            "unseal" => self.kept(),
            _ => return new,
        };
        if let Some(step) = found.last() {
            new["asked"] = step["as"].clone();
        }
        new
    }

    /// Whether the answers are sealed, and how.
    pub(super) fn sealed(&self, site: &Site, step: &Value, known: &Bindings) -> El {
        let on = step["sealed"].is_object();
        let place = site.clone();
        let mut panel = column().child(pickers::switch(
            self.k,
            "Players lock in their own answers",
            &site.key("sealed"),
            on,
            move |s| {
                place.edit(s, |step| {
                    let Some(step) = step.as_object_mut() else {
                        return;
                    };
                    if on {
                        give(step, "one");
                        step.remove("sealed");
                    } else {
                        step.insert("sealed".into(), json!({}));
                        step.remove("name_as");
                    }
                    clock::mend(step);
                })
            },
        ));
        if !on {
            return panel.child(shell::prose(
                self.k,
                "Turn this on to let each player choose from what they have, change their mind, or plan several moves.",
            ));
        }
        let at = site.child("sealed");
        let sealed = &step["sealed"];
        let flag = |key: &'static str, words: &str| {
            let (place, now) = (at.clone(), sealed[key] == true);
            pickers::switch(self.k, words, &at.key(key), now, move |s| {
                place.put(s, key, if now { Value::Null } else { json!(true) })
            })
        };
        let now = gives(step);
        if step["write"].is_null() {
            let place = site.clone();
            panel = panel.child(chooser(
                self.s,
                self.k,
                &at.key("gives"),
                "Each player gives",
                &choices(GIVES),
                now,
                move |s, kind| {
                    place.edit(s, |step| {
                        if let Some(step) = step.as_object_mut() {
                            give(step, kind);
                            clock::mend(step);
                        }
                    })
                },
            ));
        }
        if now == "number" {
            let limits = at.child("amount");
            for (key, words) in [("from", "Lowest number"), ("to", "Highest number")] {
                let value = &sealed["amount"][key];
                panel =
                    panel.child(self.expression(&limits, key, words, value, known, "number", 0));
            }
        }
        if now == "list" {
            let (most, least) = commitments::picks(step);
            let place = at.clone();
            panel = panel
                .child(pickers::number(
                    self.k,
                    self.s,
                    &at.key("picks"),
                    "How many answers",
                    most,
                    2..=commitments::MOST_PICKS,
                    move |s, n| {
                        place.edit(s, |sealed| {
                            sealed["picks"] = json!(n);
                            if sealed["least"].as_i64().is_some_and(|least| least > n) {
                                sealed["least"] = json!(n);
                            }
                        })
                    },
                ))
                .child({
                    let place = at.clone();
                    pickers::number(
                        self.k,
                        self.s,
                        &at.key("least"),
                        "And at least",
                        least,
                        1..=most,
                        move |s, n| place.put(s, "least", json!(n)),
                    )
                })
                .child(flag("repeat", "The same answer can be used twice"));
        }
        panel = panel.child(flag("change", "They can change it until they lock in"));
        let place = at.clone();
        panel = panel.child(chooser(
            self.s,
            self.k,
            &at.key("tells"),
            "Before the reveal, the others see",
            &choices(TELLS),
            sealed["tells"].as_str().unwrap_or("who"),
            move |s, tells| {
                let tells = match tells {
                    "nothing" => json!("nothing"),
                    _ => Value::Null,
                };
                place.put(s, "tells", tells)
            },
        ));
        let place = at.clone();
        let keep = sealed["keep"] == true;
        panel = panel.child(chooser(
            self.s,
            self.k,
            &at.key("keep"),
            "When every answer is in",
            &choices(OPENS),
            if keep { "keep" } else { "now" },
            move |s, when| {
                let keep = match when {
                    "keep" => json!(true),
                    _ => Value::Null,
                };
                place.put(s, "keep", keep)
            },
        ));
        if keep {
            panel = panel.child(shell::prose(
                self.k,
                "Add “Open sealed answers” or “Go through the answers” where the table should see them. That can be in another action.",
            ));
        }
        panel
    }

    /// The question a step opens or goes through.
    pub(super) fn whose_answers(
        &self,
        site: &Site,
        step: &Value,
        label: &str,
        known: &Bindings,
    ) -> El {
        let opens = step["op"] == "unseal";
        let found = match opens {
            true => self.kept(),
            false => self.readable(known),
        };
        if found.is_empty() {
            return shell::prose(
                self.k,
                if opens {
                    "No question keeps its answers sealed yet. Ask some players first, and keep what they answer."
                } else {
                    "No question is put to other players yet. Ask them first."
                },
            )
            .key(site.key("asked"));
        }
        let rows = found
            .iter()
            .map(|step| (through(step, "as").to_owned(), title(step)))
            .collect::<Vec<_>>();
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

    /// Whose sealed answers are opened, and whether it is one at a time.
    pub(super) fn opens(&self, site: &Site, step: &Value, label: &str) -> El {
        let (own, next) = (step["whose"] == "self", step["next"] == true);
        let place = site.clone();
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("whose"),
            label,
            &choices(WHOSE),
            if own { "self" } else { "everyone" },
            move |s, whose| {
                place.edit(s, |step| {
                    let Some(step) = step.as_object_mut() else {
                        return;
                    };
                    if whose == "self" {
                        step.insert("whose".into(), json!("self"));
                    } else {
                        step.remove("whose");
                        step.remove("as");
                    }
                })
            },
        ));
        let place = site.clone();
        panel = panel.child(pickers::switch(
            self.k,
            "Only the next answer in their list",
            &site.key("next"),
            next,
            move |s| {
                place.edit(s, |step| {
                    let Some(step) = step.as_object_mut() else {
                        return;
                    };
                    if next {
                        step.remove("next");
                        step.remove("as");
                    } else {
                        step.insert("next".into(), json!(true));
                    }
                })
            },
        ));
        panel
    }

    /// Which answer is acted on first.
    pub(super) fn answer_order(
        &self,
        site: &Site,
        step: &Value,
        label: &str,
        known: &Bindings,
    ) -> El {
        let by = step["order"]["by"].is_object();
        let end = match step["low_first"] == true {
            true => "low",
            false => "high",
        };
        let now = match &step["order"] {
            Value::Null => "seats".to_owned(),
            _ if by => format!("by/{end}"),
            order => format!("{}/{end}", order.as_str().unwrap_or("answer")),
        };
        let ranked = self
            .asked_by(step)
            .is_none_or(|asked| commitments::RANKED.contains(&commitments::kind(&asked)));
        let mut orders = choices(ORDERS);
        let timed = self.asked_by(step).is_some_and(|asked| quick(&asked));
        orders.retain(|(id, _)| timed || !id.starts_with("time/") || *id == now);
        // Words and cards have no highest answer.
        orders.retain(|(id, _)| ranked || !id.starts_with("answer/") || *id == now);
        let place = site.clone();
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("order"),
            label,
            &orders,
            &now,
            move |s, pick| {
                place.edit(s, |step| {
                    let Some(step) = step.as_object_mut() else {
                        return;
                    };
                    let (by, end) = pick.split_once('/').unwrap_or((pick, ""));
                    match by {
                        "answer" | "time" => step.insert("order".into(), json!(by)),
                        "by" => {
                            let held = step
                                .get("order")
                                .is_some_and(|order| order["by"].is_object());
                            if !held {
                                let by = json!({"by": literal("number", 0)});
                                step.insert("order".into(), by);
                            }
                            None
                        }
                        _ => step.remove("order"),
                    };
                    if end == "low" {
                        step.insert("low_first".into(), json!(true));
                    } else {
                        step.remove("low_first");
                    }
                })
            },
        ));
        if by {
            let order = site.child("order");
            let value = &step["order"]["by"];
            panel = panel.child(self.expression(
                &order,
                "by",
                "What they are compared by",
                value,
                known,
                "number",
                0,
            ));
        }
        let several = self
            .asked_by(step)
            .is_some_and(|asked| commitments::picks(&asked).0 > 1);
        if several || step["rounds"] == true {
            let (place, now) = (site.clone(), step["rounds"] == true);
            panel = panel.child(pickers::switch(
                self.k,
                "One answer from each player at a time",
                &site.key("rounds"),
                now,
                move |s| place.put(s, "rounds", if now { Value::Null } else { json!(true) }),
            ));
        }
        panel
    }

    /// The steps that run for each answer, and what they can read.
    pub(super) fn for_each_answer(
        &self,
        site: &Site,
        step: &Value,
        label: &str,
        known: &Bindings,
    ) -> El {
        let mut inside = known.clone();
        let name = through(step, "as");
        if !name.is_empty() {
            let kind = self.asked_by(step).map_or("text", |asked| kind_of(&asked));
            inside.insert(name.into(), entry(pretty(name), kind));
            for (part, words) in [
                ("place", "place in the order"),
                ("tied", "players on that place"),
            ] {
                let label = format!("{}, {words}", pretty(name));
                inside.insert(format!("{name}.{part}"), entry(label, "number"));
            }
            if self.asked_by(step).is_some_and(|asked| quick(&asked)) {
                inside.extend(clock::times(name));
            }
        }
        column()
            .child(shell::prose(
                self.k,
                "These steps run once for each answer, as the player who gave it. “The acting character” is that player.",
            ))
            .child(self.list(site, step, "steps", label, &inside))
    }

    /// What opening sealed answers leaves for the steps after it.
    pub(super) fn learn_opened(&self, step: &Value, known: &mut Bindings) {
        let Some(asked) = self.asked_by(step) else {
            return;
        };
        known.insert(
            through(step, "asked").into(),
            entry(title(&asked), "answers"),
        );
        let name = through(step, "as");
        if !name.is_empty() {
            known.insert(name.into(), entry(pretty(name), kind_of(&asked)));
        }
    }
}

/// What these steps do, in a line of the outline.
pub(crate) fn sentence(step: &Value) -> Option<String> {
    match through(step, "op") {
        "unseal" => Some(match (step["whose"] == "self", step["next"] == true) {
            (true, true) => "Open the player's next sealed answer".into(),
            (true, false) => "Open the player's sealed answers".into(),
            (false, true) => "Open everyone's next sealed answer".into(),
            (false, false) => "Open everyone's sealed answers".into(),
        }),
        "each_answer" => {
            let count = step["steps"].as_array().map_or(0, Vec::len);
            let steps = if count == 1 { "step" } else { "steps" };
            Some(format!("For each answer, do {count} {steps}"))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_what_a_player_gives_leaves_nothing_behind() {
        let mut step = json!({"op": "choice", "as": "bid", "type": "boolean",
            "prompt": "Accept or refuse?", "ask": {"who": "others", "none": "accept"},
            "options": [{"id": "accept", "label": "Accept", "value": true}], "sealed": {}});
        let row = step.as_object_mut().unwrap();
        for kind in ["list", "number", "list", "number", "one"] {
            give(row, kind);
            let now = Value::Object(row.clone());
            assert_eq!(gives(&now), kind, "{now}");
            let faults = commitments::faults(&now);
            assert!(faults.is_empty(), "{kind}: {faults:?}");
            assert_eq!(now["options"].is_array(), kind != "number", "{now}");
        }
    }
}
