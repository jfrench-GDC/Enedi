//! Claims that others can challenge, and their proof, as an author sets them up.
use super::*;
use enedi_core::{claims, commitments, selection};

const DOUBTERS: &[(&str, &str)] = &[
    ("others", "Every other player"),
    ("next", "The next player round the table"),
    ("previous", "The player before"),
    ("target", "The character this action is aimed at"),
];
const HEARD: &[(&str, &str)] = &[("first", "The first one"), ("turn", "Each in turn")];
const SHOWS: &[(&str, &str)] = &[("proof", "Only the proof"), ("nothing", "Only that it was")];

/// What later steps can read once a claim was open to challenge or proved.
pub(super) fn bind_result(step: &Value, known: &mut Bindings) {
    let id = through(step, "as");
    if id.is_empty() {
        return;
    }
    let words = match step["op"] == "prove" {
        true => "the claim was true",
        false => "somebody objected",
    };
    known.insert(
        id.into(),
        Binding {
            label: format!("{}, {words}", pretty(id)),
            kind: "boolean",
            capture: None,
        },
    );
}

/// How the sides of a challenge are named for later steps.
pub(super) fn results(step: &Value) -> Option<Vec<(&'static str, &'static str)>> {
    (step["op"] == "challenge").then(|| {
        vec![
            (claims::OBJECTED, "Whoever objected"),
            (claims::LET, "Everyone who let it stand"),
        ]
    })
}

/// The lists of cards that earlier steps found.
fn hands(known: &Bindings) -> Vec<(String, String)> {
    let prefix = selection::ledger("");
    known
        .iter()
        .filter(|(_, row)| row.kind == "card")
        .filter_map(|(id, row)| Some((id.strip_prefix(&prefix)?.to_owned(), row.label.clone())))
        .collect()
}

/// What a player can have claimed: what an earlier step holds, or one answer.
fn claimable(question: &Value, known: &Bindings) -> Vec<(String, String, Value)> {
    let kind = joint::kind_of(question);
    let mut rows: Vec<(String, String, Value)> = known
        .iter()
        .filter(|(id, row)| row.kind == kind && !id.contains('.'))
        .map(|(id, row)| (format!("ref/{id}"), row.label.clone(), json!({ "ref": id })))
        .collect();
    for option in question["options"].as_array().into_iter().flatten() {
        let id = through(option, "id");
        let label = option["label"].as_str().unwrap_or(id);
        rows.push((
            format!("lit/{id}"),
            format!("Always {label}"),
            json!({ "lit": id }),
        ));
    }
    rows
}

/// Point a proof at this question, and at the last thing that fits as the claim.
fn against(step: &mut Value, question: &Value, known: &Bindings) {
    let claim = match joint::kind_of(question) {
        "number" => Some(literal("number", 1)),
        _ => None,
    };
    let rows = claimable(question, known);
    let said = rows.iter().rfind(|(key, ..)| key.starts_with("ref/"));
    let said = said.or(rows.first()).map(|(.., node)| node.clone());
    step["asked"] = question["as"].clone();
    step["is"] = said.or(claim).unwrap_or(Value::Null);
    if let Some(step) = step.as_object_mut() {
        step.remove("picked");
        step.remove("needs");
    }
}

fn found(step: &mut Value, name: &str) {
    step["picked"] = json!(name);
    if let Some(step) = step.as_object_mut() {
        step.remove("asked");
        step.remove("is");
    }
}

impl Editor<'_> {
    /// What earlier steps leave that a player can have said. Whether somebody
    /// objected, or a trade was made, is nobody's claim.
    fn said(&self, known: &Bindings) -> Bindings {
        let mut said = known.clone();
        let steps = self.proc["steps"].as_array().map(Vec::as_slice);
        all_steps(steps.unwrap_or_default(), &mut |step| {
            if matches!(through(step, "op"), "challenge" | "prove" | "trade") {
                said.remove(through(step, "as"));
            }
        });
        said
    }

    /// Hold a new proof against what the steps before it leave to check.
    pub(super) fn aimed_proof(&self, mut new: Value, known: &Bindings) -> Value {
        if let Some((name, _)) = hands(known).last() {
            found(&mut new, name);
        } else if let Some(question) = self.kept().last() {
            against(&mut new, question, &self.said(known));
        }
        new
    }

    /// Who can object.
    pub(super) fn doubters(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let at = site.child("ask");
        let (ask, place) = (&step["ask"], at.clone());
        let panel = column().key(site.key("ask")).child(chooser(
            self.s,
            self.k,
            &at.key("who"),
            label,
            &choices(DOUBTERS),
            ask["who"].as_str().unwrap_or("others"),
            move |s, who| place.put(s, "who", json!(who)),
        ));
        panel.child(self.only_when(
            &at,
            ask,
            "Let only some players object…",
            "Let any of them object",
            known,
        ))
    }

    /// Whose objection counts, and the words on the two buttons.
    pub(super) fn objecting(&self, site: &Site, step: &Value, label: &str) -> El {
        let place = site.clone();
        let mut panel = column().key(site.key("order")).child(chooser(
            self.s,
            self.k,
            &site.key("order"),
            label,
            &choices(HEARD),
            step["order"].as_str().unwrap_or("first"),
            move |s, who| place.put(s, "order", json!(who)),
        ));
        for (key, words, now) in [
            ("yes", "Button to object", claims::OBJECT),
            ("no", "Button to let it pass", claims::PASS),
        ] {
            let place = site.clone();
            panel = panel.child(self.words(
                &site.key(key),
                words,
                step[key].as_str().unwrap_or(now),
                move |s, words| place.put(s, key, json!(words)),
            ));
        }
        panel
    }

    /// What the player really has, and what they said of it.
    pub(super) fn evidence(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let kept = self.kept();
        let mut rows: Vec<(String, String)> = kept
            .iter()
            .map(|question| {
                let name = through(question, "as");
                (format!("asked/{name}"), format!("Sealed {}", pretty(name)))
            })
            .collect();
        rows.extend(
            hands(known)
                .into_iter()
                .map(|(name, label)| (format!("picked/{name}"), format!("Cards in {label}"))),
        );
        if rows.is_empty() {
            return column().key(site.key("asked")).child(shell::prose(
                self.k,
                "There is nothing to check a claim against yet. Ask a question whose answers stay sealed, or find the player's cards in a step before this one.",
            ));
        }
        let now = match step["picked"].as_str() {
            Some(name) => format!("picked/{name}"),
            None => format!("asked/{}", through(step, "asked")),
        };
        let said = self.said(known);
        let (place, seen) = (site.clone(), said.clone());
        let mut panel = column().key(site.key("asked")).child(chooser(
            self.s,
            self.k,
            &site.key("asked"),
            label,
            &rows,
            &now,
            move |s, pick| {
                let question = kept
                    .iter()
                    .find(|row| pick.strip_prefix("asked/") == row["as"].as_str());
                place.edit(s, |step| match (question, pick.strip_prefix("picked/")) {
                    (Some(question), _) => against(step, question, &seen),
                    (None, Some(name)) => found(step, name),
                    _ => {}
                })
            },
        ));
        if step["picked"].is_string() {
            return panel
                .child(shell::prose(
                    self.k,
                    "The claim is true when the player has enough of these cards. Only that many are shown.",
                ))
                .child(self.expression(
                    site,
                    "needs",
                    "How many of them they need",
                    &step["needs"],
                    known,
                    "number",
                    1,
                ));
        }
        let Some(question) = self.asked_by(step) else {
            return panel;
        };
        if commitments::kind(&question) == "number" {
            return panel.child(self.expression(
                site,
                "is",
                "What the player claimed",
                &step["is"],
                known,
                "number",
                1,
            ));
        }
        let claims = claimable(&question, &said);
        let rows: Vec<(String, String)> = claims
            .iter()
            .map(|(key, label, _)| (key.clone(), label.clone()))
            .collect();
        let now = claims.iter().find(|(.., node)| *node == step["is"]);
        let now = now.map_or(String::new(), |(key, ..)| key.clone());
        let place = site.clone();
        panel = panel.child(chooser(
            self.s,
            self.k,
            &site.key("is"),
            "What the player claimed",
            &rows,
            &now,
            move |s, pick| {
                if let Some((.., node)) = claims.iter().find(|(key, ..)| key == pick) {
                    place.put(s, "is", node.clone());
                }
            },
        ));
        panel
    }

    /// What everyone sees when the claim was true.
    pub(super) fn shown(&self, site: &Site, step: &Value, label: &str) -> El {
        let place = site.clone();
        column()
            .child(chooser(
                self.s,
                self.k,
                &site.key("shows"),
                label,
                &choices(SHOWS),
                step["shows"].as_str().unwrap_or("proof"),
                move |s, what| place.put(s, "shows", json!(what)),
            ))
            .child(shell::prose(
                self.k,
                "When the claim was false, nobody learns what the player has instead.",
            ))
    }
}

/// What these steps do, in a line of the outline.
pub(crate) fn sentence(step: &Value) -> String {
    match (step["op"] == "prove", step["order"] == "turn") {
        (true, _) => "Check whether a claim was true".into(),
        (_, true) => "Let each player object in turn".into(),
        _ => "Let the first player who doubts it object".into(),
    }
}
