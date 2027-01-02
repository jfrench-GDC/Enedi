//! The Opponents page: who plays against the players with nobody at the controls,
//! what each of them does in its turn, and whom it goes for.
//!
//! Each kind reads from top to bottom as its turn does. What only some opponents
//! need stays behind a switch until it is wanted.
use super::*;
use enedi_core::opponents;

const PLAYS: &[(&str, &str)] = &[
    ("", "The first rule that fits"),
    ("all", "Every rule that fits, from the top"),
];
const AIMS: &[(&str, &str)] = &[
    ("", "Nobody"),
    ("everyone", "A player"),
    ("opponents", "Another opponent"),
    ("self", "Itself"),
];
const ORDER: &[(&str, &str)] = &[("", "The highest"), ("lowest", "The lowest")];
const TIES: &[(&str, &str)] = &[("", "Whoever sits first"), ("chance", "Chance")];

fn kinds(s: &Studio) -> Vec<Value> {
    let rows = read(s, "opponents");
    rows.as_array().cloned().unwrap_or_default()
}

/// Keep a list here. The book drops one that is empty.
fn keep(s: &mut Studio, path: &str, rows: Vec<Value>) {
    rewrite(s, path, (!rows.is_empty()).then(|| json!(rows)));
}

/// One of a few things, as buttons. The first is kept as nothing written.
fn one_of(
    k: &Kit,
    path: &str,
    label: &str,
    list: &'static [(&'static str, &'static str)],
    now: &str,
    pick: impl Fn(&mut Studio, Option<Value>) + Clone + 'static,
) -> El {
    let mut line = row().w_full().gap(6.0).flex_wrap();
    for (id, name) in list {
        let slot = if id.is_empty() { "plain" } else { id };
        let pick = pick.clone();
        let key = format!("{}-{slot}", key_of(path));
        line = line.child(press(k, name, key, *id == now, move |s| {
            pick(s, (!id.is_empty()).then(|| json!(id)))
        }));
    }
    let body = col().w_full().gap(6.0).child(paper::label(k, label));
    body.child(line)
}

/// A rule that is there only once its switch is on.
fn only_while(
    s: &Studio,
    k: &Kit,
    path: &str,
    field: &'static str,
    held: &Value,
    each: bool,
) -> El {
    let to = format!("{path}/{field}");
    let on = !held[field].is_null();
    let (words, title) = match each {
        true => ("Only some of them", "It can be anyone who"),
        false => ("Only when something is true", "It does this while"),
    };
    let body =
        col()
            .w_full()
            .gap(8.0)
            .child(pickers::switch(k, words, &key_of(&to), on, move |s| {
                let rule = json!({"lit": true, "type": "boolean"});
                write(s, &to, (!on).then_some(rule));
            }));
    if !on {
        return body;
    }
    body.child(wave3::rule_about(
        s,
        k,
        path,
        (field, title),
        &held[field],
        "boolean",
        each,
    ))
}

/// Move a row, or take it out.
fn order(k: &Kit, list: &str, at: usize, many: usize, title: &str) -> El {
    let path = key_of(&format!("{list}/{at}"));
    let mut line = row().w_full().gap(8.0).flex_wrap();
    for (words, id, to) in [
        ("Earlier", "up", at.checked_sub(1)),
        ("Later", "down", Some(at + 1).filter(|to| *to < many)),
    ] {
        if let Some(to) = to {
            let list = list.to_string();
            line = line.child(press(k, words, format!("{path}-{id}"), false, move |s| {
                let mut rows = rows_of(&read(s, &list)).cloned().collect::<Vec<_>>();
                if at.max(to) < rows.len() {
                    rows.swap(at, to);
                    keep(s, &list, rows);
                }
            }));
        }
    }
    let list = list.to_string();
    let words = format!("Remove {title}");
    line.child(press(
        k,
        &words,
        format!("{path}-remove"),
        false,
        move |s| {
            let mut rows = rows_of(&read(s, &list)).cloned().collect::<Vec<_>>();
            if at < rows.len() {
                rows.remove(at);
                keep(s, &list, rows);
            }
        },
    ))
}

/// Every action in the book, those that players press and those they do not.
fn actions(doc: &Value) -> Vec<(String, String)> {
    let whole = journeys::expand(doc).unwrap_or_else(|_| doc.clone());
    named(&whole["procedures"])
}

/// Choose an action, or press the one chosen to take it out again.
fn action(k: &Kit, doc: &Value, path: &str, label: &str, held: &Value) -> El {
    let (to, now) = (path.to_string(), held.as_str().unwrap_or("").to_string());
    let chosen: Vec<String> = Some(now.clone())
        .filter(|id| !id.is_empty())
        .into_iter()
        .collect();
    chips(
        k,
        path,
        label,
        &actions(doc),
        &chosen,
        "No actions yet. Add one on the Engine page.",
        move |s, id| write(s, &to, (id != now).then(|| json!(id))),
    )
}

/// Put a name in a list, or take it out. An empty list is not kept.
fn toggled(held: &[String], id: &str) -> Option<Value> {
    let mut next = held.to_vec();
    match next.iter().position(|row| row == id) {
        Some(at) => drop(next.remove(at)),
        None => next.push(id.to_string()),
    }
    (!next.is_empty()).then(|| json!(next))
}

fn words(rows: &Value) -> Vec<String> {
    let rows = rows_of(rows).filter_map(Value::as_str);
    rows.map(str::to_string).collect()
}

/// The balances each character has of its own.
fn balances(doc: &Value) -> Vec<(String, String)> {
    let own = rows_of(&doc["resources"])
        .filter(|row| matches!(row["owner"].as_str(), None | Some("personal")))
        .filter(|row| row["each"] != true);
    named(&json!(own.collect::<Vec<_>>()))
}

/// What players keep to themselves, by the name a rule reads it under.
fn hidden(doc: &Value) -> Vec<(String, String)> {
    let names = opponents::private(doc).into_iter();
    names
        .map(|name| {
            let (sort, id) = name.split_once('.').unwrap_or(("", &name));
            let list = match sort {
                "resource" => "resources",
                "track" => "tracks",
                "zone" => "zones",
                "value" => "values",
                _ => "derived",
            };
            let row = rows_of(&doc[list]).find(|row| row["id"] == id);
            let label = row.and_then(|row| row["label"].as_str()).unwrap_or(id);
            (name.clone(), label.to_string())
        })
        .collect()
}

/// The numbers it has when it comes into play. The rest begin as a player's do.
fn starts(s: &Studio, k: &Kit, doc: &Value, path: &str, kind: &Value) -> El {
    let list = balances(doc);
    let at = format!("{path}/starts");
    let held = kind["starts"].as_object().cloned().unwrap_or_default();
    let chosen: Vec<String> = held.keys().cloned().collect();
    let (to, now) = (at.clone(), held.clone());
    let mut body = col().w_full().gap(8.0).child(chips(
        k,
        &at,
        "Numbers of its own to begin with",
        &list,
        &chosen,
        "No numbers yet. Add one on the Tracks tab.",
        move |s, id| {
            let mut next = now.clone();
            if next.remove(id).is_none() {
                next.insert(id.to_string(), json!({"lit": 1}));
            }
            rewrite(s, &to, (!next.is_empty()).then(|| json!(next)));
        },
    ));
    for (id, number) in &held {
        let label = list.iter().find(|(have, _)| have == id);
        let label = label.map_or(id.as_str(), |(_, label)| label);
        let path = format!("{at}/{id}");
        body = body.child(nested().child(wave3::number_under(s, k, &path, label, number)));
    }
    body
}

/// When it is out of play, and what happens then.
fn falls(s: &Studio, k: &Kit, doc: &Value, path: &str, kind: &Value) -> El {
    let at = format!("{path}/out_at");
    let held = &kind["out_at"];
    let on = held.is_object();
    let list = balances(doc);
    let (to, first) = (at.clone(), list.first().map(|(id, _)| id.clone()));
    let falls = format!("{path}/falls");
    let gone = falls.clone();
    let mut body = col().w_full().gap(8.0);
    if let Some(first) = first.or_else(|| held["resource"].as_str().map(str::to_string)) {
        body = body.child(pickers::switch(
            k,
            "It is out when a number runs low",
            &key_of(&at),
            on,
            move |s| {
                let next = json!({"resource": first, "at": 0});
                write(s, &to, (!on).then_some(next));
                if on {
                    write(s, &gone, None);
                }
            },
        ));
    }
    if !on {
        return body;
    }
    let (resource, least) = (format!("{at}/resource"), format!("{at}/at"));
    let to = resource.clone();
    body.child(
        nested()
            .child(chips(
                k,
                &resource,
                "Which number",
                &list,
                &[held["resource"].as_str().unwrap_or("").to_string()],
                "No numbers yet. Add one on the Tracks tab.",
                move |s, id| write(s, &to, Some(json!(id))),
            ))
            .child(pickers::number(
                k,
                s,
                &key_of(&least.clone()),
                "Out at this or less",
                held["at"].as_i64().unwrap_or(0),
                -9_999..=9_999,
                move |s, n| write(s, &least, Some(json!(n))),
            ))
            .child(action(
                k,
                doc,
                &falls,
                "What happens then (none is nothing)",
                &kind["falls"],
            ))
            .child(paper::support(
                k,
                "The action is taken as the opponent, aimed at whoever brought it down.",
            )),
    )
}

/// Whom a rule is aimed at, and how one is chosen out of several.
fn aims(s: &Studio, k: &Kit, path: &str, rule: &Value) -> El {
    let at = format!("{path}/aims");
    let held = &rule["aims"];
    let to = at.clone();
    let from = held["from"].as_str().unwrap_or("");
    let body = one_of(
        k,
        &format!("{at}/from"),
        "Aimed at",
        AIMS,
        from,
        move |s, from| {
            let next = from.map(|from| {
                let mut held = read(s, &to);
                if !held.is_object() || from == "self" {
                    held = json!({});
                }
                held["from"] = from;
                held
            });
            rewrite(s, &to, next);
        },
    );
    if matches!(from, "" | "self") {
        return body;
    }
    let by: Vec<Value> = rows_of(&held["by"]).cloned().collect();
    let list = format!("{at}/by");
    let mut inside = nested().child(only_while(s, k, &at, "where", held, true));
    for (slot, row_) in by.iter().enumerate() {
        let path = format!("{list}/{slot}");
        let title = match slot {
            0 => "Goes for".to_string(),
            _ => "If that is a tie, goes for".to_string(),
        };
        let (order_at, label_at) = (format!("{path}/order"), format!("{path}/label"));
        let held = row_["label"].as_str().unwrap_or("");
        inside = inside.child(
            col()
                .w_full()
                .gap(8.0)
                .child(one_of(
                    k,
                    &order_at.clone(),
                    &title,
                    ORDER,
                    row_["order"]
                        .as_str()
                        .filter(|o| *o == "lowest")
                        .unwrap_or(""),
                    move |s, next| write(s, &order_at, next),
                ))
                .child(wave3::rule_about(
                    s,
                    k,
                    &path,
                    ("of", "Of this number"),
                    &row_["of"],
                    "number",
                    true,
                ))
                .child(typed(
                    s,
                    k,
                    &label_at,
                    "What to call it (empty for its own name)",
                    held,
                ))
                .child(order(k, &list, slot, by.len(), "this")),
        );
    }
    let words = match by.is_empty() {
        true => "Choose by a number",
        false => "And if that is a tie",
    };
    let first = balances(&document(s)).first().map(|(id, _)| id.clone());
    let to = list.clone();
    inside = inside.child(press(
        k,
        words,
        format!("{}-add", key_of(&list)),
        false,
        move |s| {
            let of = match &first {
                Some(id) => json!({"item": format!("resource.{id}")}),
                None => json!({"lit": 0}),
            };
            let mut rows: Vec<Value> = rows_of(&read(s, &to)).cloned().collect();
            rows.push(json!({"of": of, "order": "lowest"}));
            keep(s, &to, rows);
        },
    ));
    let ties = format!("{at}/ties");
    body.child(inside.child(one_of(
        k,
        &ties.clone(),
        "When they are still level",
        TIES,
        held["ties"].as_str().unwrap_or(""),
        move |s, next| write(s, &ties, next),
    )))
}

fn rule_card(s: &Studio, k: &Kit, doc: &Value, list: &str, rules: &[Value], at: usize) -> El {
    let (rule, path) = (&rules[at], format!("{list}/{at}"));
    let name = rule["label"].as_str().unwrap_or("");
    let most = format!("{path}/most");
    pickers::card(k, &format!("{}. {name}", at + 1), &key_of(&path))
        .child(typed(
            s,
            k,
            &format!("{path}/label"),
            "What players read when it does this",
            name,
        ))
        .child(only_while(s, k, &path, "when", rule, false))
        .child(aims(s, k, &path, rule))
        .child(action(
            k,
            doc,
            &format!("{path}/does"),
            "What it does",
            &rule["does"],
        ))
        .child(pickers::number_opt(
            k,
            s,
            &key_of(&most.clone()),
            "How often in a turn (empty for no limit)",
            rule["most"].as_i64(),
            1..=99,
            true,
            move |s, n| write(s, &most, n.map(|n| json!(n))),
        ))
        .child(order(k, list, at, rules.len(), name))
}

fn kind_card(s: &Studio, k: &Kit, doc: &Value, rows: &[Value], at: usize) -> El {
    let (kind, path) = (&rows[at], format!("opponents/{at}"));
    let name = kind["label"].as_str().unwrap_or("");
    let number = |field: &'static str, title: &str| {
        let plain = json!({"lit": 1});
        let held = if kind[field].is_null() {
            &plain
        } else {
            &kind[field]
        };
        wave3::rule_about(s, k, &path, (field, title), held, "number", false)
    };
    let mut body = pickers::card(k, name, &key_of(&path))
        .child(typed(s, k, &format!("{path}/label"), "Name", name))
        .child(number("count", "How many there are as the game begins"))
        .child(starts(s, k, doc, &path, kind));
    let secret = hidden(doc);
    let open: Vec<(String, String)> = (balances(doc).into_iter())
        .filter(|(id, _)| {
            !secret
                .iter()
                .any(|(name, _)| *name == format!("resource.{id}"))
        })
        .collect();
    let (to, chosen) = (format!("{path}/shows"), words(&kind["shows"]));
    let now = chosen.clone();
    body = body
        .child(chips(
            k,
            &to.clone(),
            "Numbers players see beside its name",
            &open,
            &chosen,
            "No numbers that players can see yet.",
            move |s, id| write(s, &to, toggled(&now, id)),
        ))
        .child(falls(s, k, doc, &path, kind))
        .child(paper::section_title(k, "Its turn").pt(8.0));
    let plays = format!("{path}/plays");
    body = body.child(one_of(
        k,
        &plays.clone(),
        "It does",
        PLAYS,
        kind["plays"].as_str().filter(|p| *p == "all").unwrap_or(""),
        move |s, next| write(s, &plays, next),
    ));
    if kind["plays"] != "all" {
        body = body.child(number("acts", "How many times in a turn"));
    }
    let list = format!("{path}/rules");
    let rules: Vec<Value> = rows_of(&kind["rules"]).cloned().collect();
    for slot in 0..rules.len() {
        body = body.child(rule_card(s, k, doc, &list, &rules, slot));
    }
    body = body.child(press(
        k,
        "Add a rule",
        format!("{}-add", key_of(&list)),
        rules.is_empty(),
        move |s| {
            let mut rows: Vec<Value> = rows_of(&read(s, &list)).cloned().collect();
            let label = format!("Rule {}", rows.len() + 1);
            rows.push(json!({"id": fresh(&rows, "rule"), "label": label}));
            keep(s, &list, rows);
        },
    ));
    body = body.child(action(
        k,
        doc,
        &format!("{path}/otherwise"),
        "When none of these fits (none is nothing)",
        &kind["otherwise"],
    ));
    if !secret.is_empty() {
        let (to, chosen) = (format!("{path}/knows"), words(&kind["knows"]));
        let now = chosen.clone();
        body = body
            .child(chips(
                k,
                &to.clone(),
                "Hidden things it knows all the same",
                &secret,
                &chosen,
                "",
                move |s, id| write(s, &to, toggled(&now, id)),
            ))
            .child(paper::support(
                k,
                "A rule that reads one of these never tells the players that it did. Whoever runs the table reads why in full.",
            ));
    }
    body.child(order(k, "opponents", at, rows.len(), name))
}

/// What the check found wrong here, each beside a way to it.
fn faults(k: &Kit, doc: &Value) -> El {
    let found = enedi_core::procedure_diagnose::diagnose(doc);
    let here = found.iter().filter(|row| row.path.starts_with("opponents"));
    let mut body = col().w_full().gap(4.0);
    for (slot, row) in here.enumerate().take(8) {
        let steps: Vec<&str> = row.path.split('.').collect();
        let at = |step: usize| steps.get(step).and_then(|at| at.parse::<usize>().ok());
        let kind = at(1).map_or(&Value::Null, |at| &doc["opponents"][at]);
        let mut place = opponents::label(kind).to_string();
        if let Some(rule) = at(3).filter(|_| steps.get(2) == Some(&"rules")) {
            place += &format!(", {}", opponents::label(&kind["rules"][rule]));
        }
        if place.is_empty() {
            place = "Opponents".into();
        }
        body = body.child(
            paper::support(k, &format!("{place}: {}", row.message))
                .key(format!("play-opponents-problem-{slot}")),
        );
    }
    body
}

/// A round that no opponent acts in yet, and one press to give them a phase.
fn no_phase(k: &Kit, doc: &Value) -> Option<El> {
    let phases: Vec<&Value> = rows_of(&doc["turns"]["phases"]).collect();
    let acts = |row: &&&Value| row["who"] == "opponents" || row["opponents"] == true;
    if phases.is_empty() || phases.iter().any(|row| acts(&row)) {
        return None;
    }
    Some(press(
        k,
        "Give the opponents a phase after the players",
        "play-opponents-phase",
        true,
        |s| {
            let mut rows: Vec<Value> = rows_of(&read(s, "turns/phases")).cloned().collect();
            let id = fresh(&rows, "opponents");
            rows.push(json!({"id": id, "label": "Opponents", "who": "opponents"}));
            rewrite(s, "turns/phases", Some(json!(rows)));
        },
    ))
}

pub(super) fn page(s: &Studio, k: &Kit, doc: &Value) -> El {
    let rows = kinds(s);
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .child(faults(k, doc))
        .child(paper::support(
            k,
            "An opponent plays its own turns by the rules you give it, with no GM and no AI. Its rules are read from the top. The table tells the players what it did, and why.",
        ));
    if !rows.is_empty() {
        let turns = doc["turns"].is_object();
        body = match no_phase(k, doc) {
            Some(add) => body.child(add),
            None if turns => body.child(paper::support(
                k,
                "Setup and turns says when opponents act in a round.",
            )),
            None => body.child(paper::support(
                k,
                "This book has no phases, so the opponents act each time a player ends the turn.",
            )),
        };
    }
    for at in 0..rows.len() {
        body = body.child(kind_card(s, k, doc, &rows, at));
    }
    body.child(press(
        k,
        "Add an opponent",
        "play-opponents-add",
        rows.is_empty(),
        |s| {
            let mut rows = kinds(s);
            let label = format!("Opponent {}", rows.len() + 1);
            rows.push(json!({"id": fresh(&rows, "opponent"), "label": label,
                "rules": [{"id": "rule", "label": "Rule 1"}]}));
            keep(s, "opponents", rows);
        },
    ))
}
