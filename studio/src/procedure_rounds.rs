//! The Turns page: the phases of a round, and who acts in each.
//!
//! A book that lists none keeps one End turn button for the whole table.
use super::*;

const WHO: &[(&str, &str)] = &[
    ("each", "One player after another"),
    ("everyone", "Everyone at once"),
];

/// The order players act in. The last two go by a number each of them has.
const ORDER: &[(&str, &str)] = &[
    ("", "As they sit"),
    ("reverse", "The other way round"),
    ("rotate", "A new first player each round"),
    ("high", "Highest number first"),
    ("low", "Lowest number first"),
];

fn phases(s: &Studio) -> Vec<Value> {
    let rows = read(s, "turns/phases");
    rows.as_array().cloned().unwrap_or_default()
}

/// Keep these phases. A round with none is no round, so the book drops it.
fn keep(s: &mut Studio, rows: Vec<Value>) {
    if rows.is_empty() {
        rewrite(s, "turns", None);
    } else {
        rewrite(s, "turns/phases", Some(json!(rows)));
    }
}

fn add(s: &mut Studio) {
    let mut rows = phases(s);
    let id = fresh(&rows, "phase");
    let label = format!("Phase {}", rows.len() + 1);
    rows.push(json!({"id": id, "label": label, "who": "each"}));
    keep(s, rows);
}

/// Everything a player can press, by name.
fn actions(doc: &Value) -> Vec<(String, String)> {
    let whole = journeys::expand(doc).unwrap_or_else(|_| doc.clone());
    let open = rows_of(&whole["procedures"]).filter(|row| row["player_action"] == true);
    named(&json!(open.collect::<Vec<_>>()))
}

/// Who goes first, and which number decides it.
fn order(s: &Studio, k: &Kit, doc: &Value, phase: &Value, path: &str) -> El {
    let held = &phase["order"];
    let ranked = held["by"].is_object();
    let now = match (ranked, held["low"] == true) {
        (true, false) => "high",
        (true, true) => "low",
        _ => held.as_str().unwrap_or(""),
    };
    let numbers: Vec<(String, String)> = rows_of(&doc["resources"])
        .filter(|row| row["owner"] != "shared" && row["each"] != true)
        .filter_map(|row| {
            let id = row["id"].as_str()?;
            Some((
                format!("resource.{id}"),
                row["label"].as_str().unwrap_or(id).into(),
            ))
        })
        .collect();
    let to = format!("{path}/order");
    let first = numbers.first().map(|(id, _)| id.clone());
    let mut line = row().w_full().gap(6.0).flex_wrap();
    for (id, name) in ORDER {
        if matches!(*id, "high" | "low") && first.is_none() && !ranked {
            continue;
        }
        let by = match ranked {
            true => held["by"].clone(),
            false => json!({"ref": first}),
        };
        let to = to.clone();
        let key = format!(
            "{}-{}",
            key_of(&to),
            if id.is_empty() { "seats" } else { id }
        );
        line = line.child(press(k, name, key, *id == now, move |s| {
            let next = match *id {
                "" => None,
                "high" => Some(json!({"by": by})),
                "low" => Some(json!({"by": by, "low": true})),
                id => Some(json!(id)),
            };
            write(s, &to, next);
        }));
    }
    let mut body = col()
        .w_full()
        .gap(6.0)
        .child(paper::label(k, "Who goes first"))
        .child(line);
    if ranked {
        let by = format!("{to}/by/ref");
        let now = held["by"]["ref"].as_str().unwrap_or("").to_string();
        body = body.child(chips(
            k,
            &by.clone(),
            "Which number",
            &numbers,
            &[now],
            "Players have no numbers yet. Add one on the Tracks tab.",
            move |s, id| write(s, &by, Some(json!(id))),
        ));
    }
    body
}

fn card(
    s: &Studio,
    k: &Kit,
    doc: &Value,
    rows: &[Value],
    at: usize,
    open: &[(String, String)],
) -> El {
    let (phase, path) = (&rows[at], format!("turns/phases/{at}"));
    let name = phase["label"].as_str().unwrap_or("");
    let who = phase["who"].as_str().unwrap_or("each");
    let mut acts = row().w_full().gap(6.0).flex_wrap();
    for (id, name) in WHO {
        let (to, at_phase) = (format!("{path}/who"), path.clone());
        acts = acts.child(press(
            k,
            name,
            format!("{}-{id}", key_of(&to)),
            *id == who,
            move |s| {
                write(s, &to, Some(json!(id)));
                if *id == "everyone" {
                    // Nobody waits for a turn here, so there is no order to keep.
                    for part in ["order", "until"] {
                        write(s, &format!("{at_phase}/{part}"), None);
                    }
                }
            },
        ));
    }
    let mut body = pickers::card(k, &format!("{}. {name}", at + 1), &key_of(&path))
        .child(typed(s, k, &format!("{path}/label"), "Name", name))
        .child(paper::label(k, "Who acts"))
        .child(acts);
    if who != "everyone" {
        body = body.child(order(s, k, doc, phase, &path));
        let (to, on) = (format!("{path}/until"), phase["until"] == "passed");
        body = body.child(pickers::switch(
            k,
            "Go round until every player has passed",
            &key_of(&to),
            on,
            move |s| write(s, &to, (!on).then(|| json!("passed"))),
        ));
    }
    let chosen: Vec<String> = rows_of(&phase["actions"])
        .filter_map(|row| row.as_str().map(str::to_string))
        .collect();
    let (to, held) = (format!("{path}/actions"), chosen.clone());
    body = body
        .child(chips(
            k,
            &to.clone(),
            "Only these actions",
            open,
            &chosen,
            "No player actions yet. Add one on the Engine page.",
            move |s, id| {
                let mut next = held.clone();
                match next.iter().position(|row| row == id) {
                    Some(at) => drop(next.remove(at)),
                    None => next.push(id.to_string()),
                }
                write(s, &to, (!next.is_empty()).then(|| json!(next)));
            },
        ))
        .child(paper::support(
            k,
            "With none chosen, a player can take any action in this phase.",
        ));
    let mut line = row().w_full().gap(8.0).flex_wrap();
    for (words, id, to) in [
        ("Earlier", "up", at.checked_sub(1)),
        ("Later", "down", Some(at + 1).filter(|to| *to < rows.len())),
    ] {
        if let Some(to) = to {
            line = line.child(press(
                k,
                words,
                format!("{}-{id}", key_of(&path)),
                false,
                move |s| {
                    let mut rows = phases(s);
                    if to < rows.len() {
                        rows.swap(at, to);
                        keep(s, rows);
                    }
                },
            ));
        }
    }
    line = line.child(press(
        k,
        &format!("Remove {name}"),
        format!("{}-remove", key_of(&path)),
        false,
        move |s| {
            let mut rows = phases(s);
            if at < rows.len() {
                rows.remove(at);
                keep(s, rows);
            }
        },
    ));
    body.child(line)
}

pub(super) fn page(s: &Studio, k: &Kit, doc: &Value) -> El {
    let rows = phases(s);
    let mut body = col().w_full().min_w(0.0).gap(12.0).child(paper::support(
        k,
        if rows.is_empty() {
            "Anyone can act at any time, and one End turn button ends the turn for the whole table. Add a phase to give each player a turn."
        } else {
            "A round plays these phases in order, then starts again. What lasts for turns or rounds counts down when a round ends."
        },
    ));
    let open = actions(doc);
    for at in 0..rows.len() {
        body = body.child(card(s, k, doc, &rows, at, &open));
    }
    body.child(press(k, "Add a phase", "play-turns-add", true, add))
}
