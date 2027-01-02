//! Who answers a question, and what their answers change.
//!
//! An author names a seat by where it sits, never by a character. This file
//! draws that choice and writes the `ask` and `asked` fields the rules read.
use super::*;
use enedi_core::seats;

const WHO: &[(&str, &str)] = &[
    ("", "The acting player"),
    ("target", "The character this action is aimed at"),
    ("next", "The next player round the table"),
    ("previous", "The player before"),
    ("others", "Every other player, together"),
    ("everyone", "Everyone, together"),
    ("team", "The rest of the team, together"),
    ("rivals", "Every player outside the team, together"),
    ("gm", "The GM"),
];

/// What a seat step does.
const SEATS: &[(&str, &str)] = &[
    ("out", "Leave the game"),
    ("back", "Come back into the game"),
    ("team", "Join a team"),
    ("role", "Get a role"),
    ("show", "Show the role to the table"),
    ("give", "Hand the acting character to the selected player"),
    ("take", "Play the selected character as well"),
    ("return", "Give the character back to its own player"),
];

/// What a turn step does.
const TURNS: &[(&str, &str)] = &[
    ("again", "Give another turn"),
    ("skip", "Miss the next turn"),
    ("more", "Get more actions of a kind"),
    ("choose_phase", "Choose a phase to play this round"),
    ("first", "Go first the next time round"),
    ("done", "End this turn with the action"),
    ("end_phase", "End the phase after this turn"),
    ("end_round", "End the round after this turn"),
];

/// Whether several seats answer a question at once.
pub(super) fn together(step: &Value) -> bool {
    !step["participants"].is_null() || step["ask"]["who"].as_str().is_some_and(seats::several)
}

/// What a new reader of a question's answers is called, and what it writes.
struct Answered {
    key: String,
    label: String,
    node: Value,
}

fn key_of(node: &Value) -> String {
    let (question, gave) = (through(node, "asked"), through(node, "gave"));
    format!("asked/{question}/{gave}")
}

/// Hand a question to other seats. Its answers stay, unless they cannot be theirs.
fn put_to(step: &mut serde_json::Map<String, Value>, who: &str) {
    let ruled = step.get("participant").is_some_and(|seat| seat == "gm");
    if who == "gm" || who.is_empty() {
        // One player picks from a list again, whatever each of them gave before.
        if step.contains_key("sealed") {
            joint::give(step, "one");
            step.remove("sealed");
        }
    }
    if who == "gm" {
        step.remove("ask");
        step.remove("participants");
        step.insert("participant".into(), json!("gm"));
        step.insert("type".into(), json!("number"));
        step.insert(
            "external".into(),
            json!({"domain": {"type": "integer", "min": 0, "max": 20}}),
        );
        return;
    }
    step.remove("participant");
    step.remove("external");
    if who.is_empty() {
        step.remove("ask");
        return;
    }
    step.remove("participants");
    let several = seats::several(who) && !step.contains_key("sealed");
    let kind = step.get("type").and_then(Value::as_str);
    let listed = matches!(kind, Some("text" | "card" | "face"));
    if ruled || (several && listed) {
        fields::answer_with(step, "boolean", "");
    }
    if several {
        // They all see the same answers, so none depends on who is looking.
        let options = step.get_mut("options").and_then(Value::as_array_mut);
        for option in options.into_iter().flatten() {
            let Some(option) = option.as_object_mut() else {
                continue;
            };
            for key in ["when", "at_least", "only"] {
                option.remove(key);
            }
            if option.remove("each").is_some() {
                option.insert("label".into(), json!("Another answer"));
                option.insert("value".into(), json!(0));
            }
        }
    }
    let mut ask = step.remove("ask").filter(Value::is_object);
    let ask = ask.get_or_insert_with(|| json!({}));
    ask["who"] = json!(who);
    if several {
        ask.as_object_mut().map(|ask| ask.remove("none"));
    }
    step.insert("ask".into(), ask.take());
}

impl Editor<'_> {
    /// Who is asked, which of them may answer, and what stands when nobody can.
    pub(super) fn who_is_asked(&self, site: &Site, step: &Value, known: &Bindings) -> El {
        let ask = &step["ask"];
        let now = match step["participant"] == "gm" {
            true => "gm",
            false => through(ask, "who"),
        };
        let place = site.clone();
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("participant"),
            "Who is asked",
            &choices(WHO),
            now,
            move |s, who| {
                place.edit(s, |step| {
                    if let Some(step) = step.as_object_mut() {
                        put_to(step, who);
                    }
                })
            },
        ));
        if !ask.is_object() {
            return panel;
        }
        let at = site.child("ask");
        let several = seats::several(now);
        let (words, rule) = if ask["when"].is_null() {
            ("Ask only some players…", literal("boolean", 1))
        } else {
            panel = panel.child(self.expression(
                &at,
                "when",
                "Ask a player only when",
                &ask["when"],
                known,
                "boolean",
                0,
            ));
            ("Ask whoever sits there", Value::Null)
        };
        let place = at.clone();
        panel = panel.child(press(self.k, words, at.key("when"), false, move |s| {
            place.put(s, "when", rule.clone())
        }));
        panel = panel.child(self.sealed(site, step, known));
        if several && step["sealed"].is_null() {
            return panel.child(shell::prose(
                self.k,
                "Play goes on once each of them has answered. Nobody sees another answer before that.",
            ));
        }
        if step["options"].is_null() {
            return panel;
        }
        let (title, otherwise) = match step["sealed"].is_null() {
            true => ("If there is nobody to ask", "Refuse the action"),
            false => ("If a player has no answer to give", "They sit this one out"),
        };
        let mut answers = choices(&[("", otherwise)]);
        answers.extend(named_answers(step));
        let place = at.clone();
        panel.child(chooser(
            self.s,
            self.k,
            &at.key("none"),
            title,
            &answers,
            through(ask, "none"),
            move |s, id| {
                place.put(
                    s,
                    "none",
                    match id {
                        "" => Value::Null,
                        id => json!(id),
                    },
                )
            },
        ))
    }

    /// Each question an earlier step put to another seat, and each answer to it.
    fn answered(&self, known: &Bindings) -> Vec<Answered> {
        let questions = self.questions(known);
        let mut found = vec![];
        let steps = self.proc["steps"].as_array().map(Vec::as_slice);
        all_steps(steps.unwrap_or_default(), &mut |step| {
            let id = through(step, "as");
            if matches!(through(step, "op"), "trick" | "climb") && known.contains_key(id) {
                let what = match step["op"] == "trick" {
                    true => "the trick",
                    false => "the cards",
                };
                let node = json!({"asked": id});
                found.push(Answered {
                    key: key_of(&node),
                    label: format!("Whoever won {what} · {}", pretty(id)),
                    node,
                });
            }
        });
        for step in &questions {
            let id = through(step, "as");
            // These sit on one line, so a question is named only to tell two apart.
            let which = match questions.len() {
                1 => String::new(),
                _ => format!(" · {}", pretty(id)),
            };
            let who = if together(step) {
                "Each who"
            } else {
                "Whoever"
            };
            let all = match together(step) {
                true => "Everyone asked".to_owned(),
                false => "Whoever was asked".to_owned(),
            };
            let results = bids::results(step).or_else(|| deals::results(step));
            let results = results.or_else(|| claims::results(step));
            if let Some(results) = results.or_else(|| stakes::results(step)) {
                for (gave, words) in results {
                    let node = json!({"asked": id, "gave": gave});
                    found.push(Answered {
                        key: key_of(&node),
                        label: format!("{words}{which}"),
                        node,
                    });
                }
                continue;
            }
            let node = json!({"asked": id});
            found.push(Answered {
                key: key_of(&node),
                label: all + &which,
                node,
            });
            for (answer, label) in named_answers(step) {
                let node = json!({"asked": id, "gave": answer});
                let said: String = label.chars().take(20).collect();
                found.push(Answered {
                    key: key_of(&node),
                    label: format!("{who} said {said}{which}"),
                    node,
                });
            }
        }
        // A step on a board keeps whose pieces it was about in the same way.
        all_steps(steps.unwrap_or_default(), &mut |step| {
            let id = through(step, "as");
            let does = through(step, "do");
            if step["op"] == "board" && does != "crossing" && known.contains_key(id) {
                let node = json!({"asked": id, "gave": enedi_core::boards::play::OWNERS});
                found.push(Answered {
                    key: key_of(&node),
                    label: format!("Whoever had the pieces · {}", pretty(id)),
                    node,
                });
            }
        });
        found
    }

    /// More characters a step can change: the ones who answered a question,
    /// and the ones an earlier step picked.
    pub(super) fn answerers(&self, known: &Bindings) -> Vec<(String, String)> {
        let mut rows = self.counted(known);
        let picked = self.picked_seats(known).into_iter();
        let picked = picked.chain(self.event_seats(known));
        rows.extend(picked.map(|(key, _, label)| (key, label)));
        rows
    }

    fn counted(&self, known: &Bindings) -> Vec<(String, String)> {
        let rows = self.answered(known).into_iter();
        rows.map(|row| (row.key, row.label)).collect()
    }

    pub(super) fn turn_does(&self, site: &Site, step: &Value, label: &str) -> El {
        let mut kinds = Vec::new();
        let turns = self.doc.get("turns").unwrap_or(&Value::Null);
        for row in turns["kinds"].as_array().into_iter().flatten() {
            let id = pid(row).to_owned();
            kinds.push((id.clone(), row["label"].as_str().unwrap_or(&id).to_owned()));
        }
        let mut offered = choices(TURNS);
        let does = through(step, "do");
        if kinds.is_empty() && does != "more" {
            // The Turns page has no kinds of action yet, so there is none to give.
            offered.retain(|(id, _)| id != "more");
        }
        let waits = turns["phases"].as_array().into_iter().flatten();
        let waits = waits.filter(|row| row["when"] == "chosen");
        let waits: Vec<(String, String)> = waits
            .map(|row| (pid(row).to_owned(), label_of(row)))
            .collect();
        if waits.is_empty() && does != "choose_phase" {
            offered.retain(|(id, _)| id != "choose_phase");
        }
        let first = kinds.first().map(|(id, _)| id.clone()).unwrap_or_default();
        let phase = waits.first().map(|(id, _)| id.clone()).unwrap_or_default();
        let place = site.clone();
        let panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("do"),
            label,
            &offered,
            does,
            move |s, does| {
                place.edit(s, |step| {
                    step["do"] = json!(does);
                    for key in ["kind", "amount", "phase"] {
                        step.as_object_mut().map(|row| row.remove(key));
                    }
                    if does == "more" {
                        step["kind"] = json!(first);
                    }
                    if does == "choose_phase" {
                        step["phase"] = json!(phase);
                    }
                    if does.starts_with("end") || does == "done" {
                        // A phase or a round ends for everybody.
                        step.as_object_mut().map(|row| row.remove("target"));
                    }
                })
            },
        ));
        if does == "choose_phase" {
            let place = site.clone();
            return panel.child(chooser(
                self.s,
                self.k,
                &site.key("phase"),
                "Which phase",
                &waits,
                through(step, "phase"),
                move |s, id| place.put(s, "phase", json!(id)),
            ));
        }
        if does != "more" {
            return panel;
        }
        let (place, count) = (site.clone(), site.clone());
        let amount = step["amount"]["lit"].as_i64().unwrap_or(1);
        panel
            .child(chooser(
                self.s,
                self.k,
                &site.key("kind"),
                "Which kind",
                &kinds,
                through(step, "kind"),
                move |s, kind| place.put(s, "kind", json!(kind)),
            ))
            .child(pickers::number(
                self.k,
                self.s,
                &site.key("amount"),
                "How many more",
                amount,
                1..=9,
                move |s, n| count.put(s, "amount", json!({"lit": n})),
            ))
    }

    /// What happens to a character's place at the table.
    pub(super) fn seat_does(&self, site: &Site, step: &Value, label: &str) -> El {
        let does = through(step, "do").to_owned();
        let named = |list: &str| -> Vec<(String, String)> {
            let table = self.doc.get("table").unwrap_or(&Value::Null);
            let rows = table[list].as_array().into_iter().flatten();
            rows.map(|row| (pid(row).to_owned(), label_of(row)))
                .collect()
        };
        let (teams, roles) = (named("teams"), named("roles"));
        let mut offered = choices(SEATS);
        // The Teams and roles page has none yet, so there is none to give.
        offered.retain(|(id, _)| {
            *id == does
                || match id.as_str() {
                    "team" => !teams.is_empty(),
                    "role" | "show" => !roles.is_empty(),
                    _ => true,
                }
        });
        let firsts = [&teams, &roles].map(|rows| rows.first().map(|(id, _)| id.clone()));
        let place = site.clone();
        let panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("do"),
            label,
            &offered,
            &does,
            move |s, does| {
                place.edit(s, |step| {
                    step["do"] = json!(does);
                    for key in ["team", "role"] {
                        step.as_object_mut().map(|row| row.remove(key));
                    }
                    match (does, &firsts) {
                        ("team", [Some(team), _]) => step["team"] = json!(team),
                        ("role", [_, Some(role)]) => step["role"] = json!(role),
                        ("give" | "take", _) => {
                            step.as_object_mut().map(|row| row.remove("target"));
                        }
                        _ => {}
                    }
                })
            },
        ));
        let (part, rows, title) = match does.as_str() {
            "team" => ("team", teams, "Which team"),
            "role" => ("role", roles, "Which role"),
            _ => return panel,
        };
        let place = site.clone();
        panel.child(chooser(
            self.s,
            self.k,
            &site.key(part),
            title,
            &rows,
            through(step, part),
            move |s, id| place.put(s, part, json!(id)),
        ))
    }

    /// Whose turn a step changes, where it is about one seat's.
    pub(super) fn turn_of(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let does = through(step, "do");
        if does.starts_with("end") || matches!(does, "done" | "give" | "take") {
            return column();
        }
        let mut seats = choices(&[
            ("self", "The acting character"),
            ("other", "The selected other character"),
        ]);
        seats.extend(self.answerers(known));
        let (place, write) = (site.clone(), self.target_node(known));
        chooser(
            self.s,
            self.k,
            &site.key("target"),
            label,
            &seats,
            &Self::target_key(step),
            move |s, pick| place.put(s, "target", write(pick)),
        )
    }

    /// Who a step changes now, as the key its chooser uses.
    pub(super) fn target_key(step: &Value) -> String {
        match &step["target"] {
            node if node["asked"].is_string() => key_of(node),
            node if node["picked"].is_string() => compose::key_of(node).unwrap_or_default(),
            node if node["event"].is_string() => answers::key_of(node).unwrap_or_default(),
            target => target.as_str().unwrap_or("self").to_owned(),
        }
    }

    /// What a chooser's key writes as a step's target.
    pub(super) fn target_node(&self, known: &Bindings) -> impl Fn(&str) -> Value + Clone + use<> {
        let rows: Vec<(String, Value)> = self
            .answered(known)
            .into_iter()
            .map(|row| (row.key, row.node))
            .chain((self.picked_seats(known).into_iter()).map(|(key, node, _)| (key, node)))
            .chain((self.event_seats(known).into_iter()).map(|(key, node, _)| (key, node)))
            .collect();
        move |pick| match pick {
            "other" => json!("other"),
            pick => rows
                .iter()
                .find(|(key, _)| key == pick)
                .map_or(Value::Null, |(_, node)| node.clone()),
        }
    }

    /// The first count of answers this step could read, when it can read any.
    pub(super) fn first_count(&self, known: &Bindings) -> Option<Value> {
        self.answered(known).into_iter().next().map(|row| row.node)
    }

    /// How many seats gave an answer.
    pub(super) fn count_of(
        &self,
        site: &Site,
        node: &Value,
        known: &Bindings,
        store: impl Fn(&mut Studio, Value) + Clone + 'static,
    ) -> El {
        let write = self.target_node(known);
        chooser(
            self.s,
            self.k,
            &site.key("asked"),
            "Count the players",
            &self.counted(known),
            &key_of(node),
            move |s, pick| store(s, write(pick)),
        )
    }
}

/// The answers of a question that have a name of their own.
pub(super) fn named_answers(step: &Value) -> Vec<(String, String)> {
    let rows = step["options"].as_array().into_iter().flatten();
    rows.filter(|row| row["each"].is_null())
        .filter_map(|row| {
            let id = row["id"].as_str()?;
            Some((
                id.to_owned(),
                row["label"].as_str().unwrap_or(id).to_owned(),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_number_put_back_to_one_player_has_answers_again() {
        for who in ["", "gm", "next"] {
            let mut step = json!({"op": "choice", "as": "bid", "type": "boolean",
                "prompt": "Bid", "ask": {"who": "everyone"}, "sealed": {},
                "options": [{"id": "accept", "label": "Accept", "value": true}]});
            let row = step.as_object_mut().unwrap();
            joint::give(row, "number");
            put_to(row, who);
            let sealed = who == "next";
            assert_eq!(row.contains_key("sealed"), sealed, "{who}: {row:?}");
            let listed = row.get("options").is_some_and(Value::is_array);
            assert_eq!(listed, !sealed, "{who}: {row:?}");
        }
    }
}
