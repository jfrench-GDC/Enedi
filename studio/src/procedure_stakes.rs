//! Rounds of stakes, paying a pot by what each put in, and duties to work
//! through, as an author sets them up.
use super::*;
use enedi_core::{duties, pots, selection};

const PLAYERS: &[(&str, &str)] = &[
    ("everyone", "Everyone, from whoever acts"),
    ("others", "Every other player"),
];
const WINS: &[(&str, &str)] = &[("high", "The highest"), ("low", "The lowest")];
const ORDERS: &[(&str, &str)] = &[
    ("listed", "Nobody, as they lie"),
    ("chosen", "The acting player"),
];

fn owned(row: &Value) -> bool {
    row["owner"] == "personal" && row["each"] != true
}

/// A new step that fills a pot or pays it, about the first value players have.
pub(super) fn fresh(
    op: &str,
    name: &str,
    doc: &serde_json::Map<String, Value>,
    pot: &str,
) -> Option<Value> {
    let rows = doc.get("resources").and_then(Value::as_array)?;
    let mut own = rows.iter().filter(|row| owned(row)).map(pid);
    let resource = own.next()?;
    Some(match op {
        "stake" => json!({"op": "stake", "as": name, "ask": {"who": "everyone"}, "pot": pot,
            "resource": resource}),
        _ => {
            let by = own.next().unwrap_or_else(|| resource.clone());
            json!({"op": "share_out", "as": name, "pot": pot, "resource": resource,
                "by": {"ref": format!("resource.{by}")}})
        }
    })
}

fn entry(label: String, kind: &'static str) -> Binding {
    Binding {
        label,
        kind,
        capture: None,
    }
}

/// What later steps can read once a round, a payment or a list of duties is over.
pub(super) fn bind_result(step: &Value, known: &mut Bindings) {
    let id = through(step, "as");
    if id.is_empty() {
        return;
    }
    let mut keep = |part: &str, words: &str, kind: &'static str| {
        let label = format!("{}, {words}", pretty(id));
        known.insert(format!("{id}{part}"), entry(label, kind));
    };
    match through(step, "op") {
        "stake" => {
            keep("", "what is in the pot", "number");
            let left = format!(".{}", pots::LEFT);
            keep(&left, "players still in", "number");
        }
        "share_out" => keep("", "how much was won", "number"),
        _ => {
            keep(".kept", "all were done", "boolean");
            keep(".left", "how many were not done", "number");
        }
    }
}

/// How the sides of a round or a payment are named for later steps.
pub(super) fn results(step: &Value) -> Option<Vec<(&'static str, &'static str)>> {
    match through(step, "op") {
        "stake" => Some(vec![
            (pots::IN, "Everyone still in"),
            (pots::OUT, "Everyone who dropped out"),
        ]),
        "share_out" => Some(vec![(pots::WON, "Everyone who won something")]),
        _ => None,
    }
}

impl Editor<'_> {
    /// Who puts something in.
    pub(super) fn stakers(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let at = site.child("ask");
        let (ask, place) = (&step["ask"], at.clone());
        let panel = column().key(site.key("ask")).child(chooser(
            self.s,
            self.k,
            &at.key("who"),
            label,
            &choices(PLAYERS),
            ask["who"].as_str().unwrap_or("everyone"),
            move |s, who| place.put(s, "who", json!(who)),
        ));
        panel.child(self.only_when(
            &at,
            ask,
            "Let only some players take part…",
            "Let all of them take part",
            known,
        ))
    }

    /// What is put in, or paid out.
    pub(super) fn staked(&self, site: &Site, step: &Value, label: &str) -> El {
        let rows: Vec<(String, String)> = self
            .definitions("resources")
            .filter(|row| owned(row))
            .map(|row| (pid(row), label_of(row)))
            .collect();
        let place = site.clone();
        chooser(
            self.s,
            self.k,
            &site.key("resource"),
            label,
            &rows,
            through(step, "resource"),
            move |s, id| place.put(s, "resource", json!(id)),
        )
    }

    /// The limits of a round, each of which an author can leave out.
    pub(super) fn stake_limits(&self, site: &Site, step: &Value, known: &Bindings) -> El {
        let mut panel = column().key(site.key("raise")).child(shell::prose(
            self.k,
            "Each player in turn matches the highest, raises it or drops out. Whoever has too little puts in the rest and can still win as much from each of the others.",
        ));
        for part in [
            (
                "first",
                "Each player first puts in",
                "Have them put something in first…",
                1,
            ),
            ("raise", "A raise is at least", "Set a smallest raise…", 2),
            (
                "most",
                "Nobody puts in more than",
                "Set the most for one round…",
                10,
            ),
        ] {
            panel = panel.child(self.maybe_number(site, step, part, known));
        }
        panel.child(self.on_or_off(
            site,
            step,
            "grows",
            "Each raise is at least as big as the one before",
        ))
    }

    /// Who wins each part of a pot.
    pub(super) fn winning(&self, site: &Site, step: &Value, known: &Bindings) -> El {
        let place = site.clone();
        let low = step["low"] == true;
        column()
            .key(site.key("by"))
            .child(shell::prose(
                self.k,
                "Each player can win only as much from the others as they put in themselves. What nobody matched goes back. Whoever dropped out wins nothing.",
            ))
            .child(chooser(
                self.s,
                self.k,
                &site.key("low"),
                "Who wins",
                &choices(WINS),
                if low { "low" } else { "high" },
                move |s, end| {
                    let low = if end == "low" { json!(true) } else { Value::Null };
                    place.put(s, "low", low)
                },
            ))
            .child(self.expression(
                site,
                "by",
                "Of this number",
                &step["by"],
                known,
                "number",
                0,
            ))
            .child(self.on_or_off(
                site,
                step,
                "keep",
                "What does not divide stays in the pot",
            ))
    }

    /// Who orders the duties, and the words they see when it is a player.
    pub(super) fn duty_order(&self, site: &Site, step: &Value, label: &str) -> El {
        let place = site.clone();
        let chosen = step["order"] == "chosen";
        let panel = column().key(site.key("order")).child(chooser(
            self.s,
            self.k,
            &site.key("order"),
            label,
            &choices(ORDERS),
            if chosen { "chosen" } else { "listed" },
            move |s, who| {
                place.edit(s, |step| {
                    step["order"] = json!(who);
                    if who != "chosen" {
                        step["prompt"] = Value::Null;
                    }
                })
            },
        ));
        if !chosen {
            return panel;
        }
        let place = site.clone();
        panel.child(self.words(
            &site.key("prompt"),
            "Words the player sees",
            step["prompt"].as_str().unwrap_or(duties::ASKS),
            move |s, words| place.put(s, "prompt", json!(words)),
        ))
    }

    /// When a duty can be done. It is tested just before each one.
    pub(super) fn duty_able(&self, site: &Site, step: &Value, known: &Bindings) -> El {
        let kinds = compose::of_sources(&step["from"], known);
        let mut inside = known.clone();
        inside.insert(
            selection::ITEM.into(),
            entry(String::new(), kinds.unwrap_or("card")),
        );
        let place = site.clone();
        let panel = column().key(site.key("able"));
        if step["able"].is_null() {
            return panel.child(press(
                self.k,
                "Say when one can be done…",
                site.key("able/add"),
                false,
                move |s| place.put(s, "able", literal("boolean", 1)),
            ));
        }
        panel
            .child(self.expression(
                site,
                "able",
                "One can be done only when",
                &step["able"],
                &inside,
                "boolean",
                0,
            ))
            .child(press(
                self.k,
                "Every one can be done",
                site.key("able/remove"),
                false,
                move |s| place.put(s, "able", Value::Null),
            ))
    }

    /// What is done for each duty, and once for the first that cannot be.
    pub(super) fn duty_steps(
        &self,
        site: &Site,
        step: &Value,
        field: &'static str,
        label: &str,
        known: &Bindings,
    ) -> El {
        let mut inside = known.clone();
        let name = through(step, "as");
        if !name.is_empty() {
            let kind = match compose::of_sources(&step["from"], known) {
                Some("card") | None => "card",
                _ => "entity",
            };
            inside.insert(name.into(), entry(pretty(name), kind));
            let label = format!("{}, number of its pile", pretty(name));
            inside.insert(format!("{name}.list"), entry(label, "number"));
        }
        let words = match field {
            "steps" => "These steps run once for each one, in order.",
            _ => "These steps run once, and the rest is not done. What was done before stays done.",
        };
        column()
            .child(self.list(site, step, field, label, &inside))
            .child(shell::prose(self.k, words))
    }
}

/// What these steps do, in a line of the outline.
pub(crate) fn sentence(step: &Value) -> String {
    match through(step, "op") {
        "stake" => "Put stakes into a pot, in turn".into(),
        "share_out" => "Pay a pot by what each put in".into(),
        _ => {
            let count = step["steps"].as_array().map_or(0, Vec::len);
            let steps = if count == 1 { "step" } else { "steps" };
            format!("For each duty, do {count} {steps}")
        }
    }
}
