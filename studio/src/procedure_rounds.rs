//! The Turns page: the phases of a round, and who acts in each.
//!
//! A book that lists none keeps one End turn button for the whole table.
use super::*;

const WHO: &[(&str, &str)] = &[
    ("each", "One player after another"),
    ("everyone", "Everyone at once"),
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

fn card(s: &Studio, k: &Kit, rows: &[Value], at: usize, open: &[(String, String)]) -> El {
    let (phase, path) = (&rows[at], format!("turns/phases/{at}"));
    let name = phase["label"].as_str().unwrap_or("");
    let who = phase["who"].as_str().unwrap_or("each");
    let mut acts = row().w_full().gap(6.0).flex_wrap();
    for (id, name) in WHO {
        let to = format!("{path}/who");
        acts = acts.child(press(
            k,
            name,
            format!("{}-{id}", key_of(&to)),
            *id == who,
            move |s| write(s, &to, Some(json!(id))),
        ));
    }
    let mut body = pickers::card(k, &format!("{}. {name}", at + 1), &key_of(&path))
        .child(typed(s, k, &format!("{path}/label"), "Name", name))
        .child(paper::label(k, "Who acts"))
        .child(acts);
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
        body = body.child(card(s, k, &rows, at, &open));
    }
    body.child(press(k, "Add a phase", "play-turns-add", true, add))
}
