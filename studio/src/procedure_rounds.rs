//! The Turns page: what a table needs to start, the phases of a round, and who
//! acts in each.
//!
//! A book that lists none keeps one End turn button for the whole table.
use super::*;

const WHO: &[(&str, &str)] = &[
    ("each", "One player after another"),
    ("everyone", "Everyone at once"),
    ("opponents", "The opponents, by their own rules"),
];

/// The order players act in. The last two go by a number each of them has.
const ORDER: &[(&str, &str)] = &[
    ("", "As they sit"),
    ("reverse", "The other way round"),
    ("rotate", "A new first player each round"),
    ("high", "Highest number first"),
    ("low", "Lowest number first"),
    ("choosers", "Whoever chose the phase first"),
];

/// Whether a phase is part of every round.
const WHEN: &[(&str, &str)] = &[
    ("", "Every round"),
    ("chosen", "Only when somebody chooses it"),
];
/// The same for a phase that the game can begin with.
const OPENING: &[(&str, &str)] = &[("", "Every round"), ("first", "Only as the game begins")];

/// When a phase of turns is over.
const UNTIL: &[(&str, &str)] = &[
    ("", "Each player has had a turn"),
    ("passed", "Every player has passed"),
    ("in_a_row", "All pass one after another"),
    ("ended", "A rule ends it"),
];

/// When the count of a kind of action starts again.
const SPANS: &[(&str, &str)] = &[
    ("turn", "Each turn"),
    ("phase", "Each phase"),
    ("round", "Each round"),
];

/// Who takes the first turn of a game.
const FIRST: &[(&str, &str)] = &[
    ("seat", "Whoever sits first"),
    ("random", "Anyone, by chance"),
];

/// Buttons for one choice out of a few. The first one is kept as no value.
fn one_of(
    k: &Kit,
    label: &str,
    path: &str,
    rows: &'static [(&'static str, &'static str)],
    now: &str,
) -> El {
    let mut line = row().w_full().gap(6.0).flex_wrap();
    for (at, (id, name)) in rows.iter().enumerate() {
        let to = path.to_string();
        let on = *id == now || (at == 0 && now.is_empty());
        let part = if id.is_empty() { "once" } else { id };
        line = line.child(press(
            k,
            name,
            format!("{}-{part}", key_of(path)),
            on,
            move |s| {
                write(s, &to, (at > 0).then(|| json!(id)));
                if let Some(phase) = to
                    .strip_suffix("/until")
                    .filter(|_| matches!(*id, "" | "ended"))
                {
                    // Nobody passes here, so nothing is left open after a pass.
                    write(s, &format!("{phase}/after_pass"), None);
                }
                if to.ends_with("/when") {
                    let rows = phases(s);
                    keep(s, rows);
                }
            },
        ));
    }
    col()
        .w_full()
        .gap(6.0)
        .child(paper::label(k, label))
        .child(line)
}

/// Add an action to a list, or take it out. An empty list is not kept.
fn toggle(held: &[String], id: &str) -> Option<Value> {
    let mut next = held.to_vec();
    match next.iter().position(|row| row == id) {
        Some(at) => drop(next.remove(at)),
        None => next.push(id.to_string()),
    }
    (!next.is_empty()).then(|| json!(next))
}

fn ids(rows: &Value) -> Vec<String> {
    let rows = rows_of(rows).filter_map(Value::as_str);
    rows.map(str::to_string).collect()
}

fn kinds(s: &Studio) -> Vec<Value> {
    let rows = read(s, "turns/kinds");
    rows.as_array().cloned().unwrap_or_default()
}

/// One kind of action: which ones are of it, how many, and whether one is a must.
fn kind(s: &Studio, k: &Kit, rows: &[Value], at: usize, open: &[(String, String)]) -> El {
    let (kind, path) = (&rows[at], format!("turns/kinds/{at}"));
    let name = kind["label"].as_str().unwrap_or("");
    let chosen = ids(&kind["actions"]);
    // An action has one kind, so those of another are not offered here.
    let others: Vec<String> = (rows.iter().enumerate())
        .filter(|(other, _)| *other != at)
        .flat_map(|(_, row)| ids(&row["actions"]))
        .collect();
    let free = open.iter().filter(|(id, _)| !others.contains(id));
    let free: Vec<(String, String)> = free.cloned().collect();
    let (to, held) = (format!("{path}/actions"), chosen.clone());
    let (limit, must) = (format!("{path}/limit"), format!("{path}/must"));
    let on = kind["must"] == true;
    pickers::card(k, name, &key_of(&path))
        .child(typed(s, k, &format!("{path}/label"), "Name", name))
        .child(chips(
            k,
            &to.clone(),
            "Actions of this kind",
            &free,
            &chosen,
            "Every player action has a kind already.",
            move |s, id| write(s, &to, toggle(&held, id)),
        ))
        .child(pickers::number_opt(
            k,
            s,
            &key_of(&limit.clone()),
            "How many a player can take (empty for no limit)",
            kind["limit"].as_i64(),
            0..=99,
            true,
            move |s, n| write(s, &limit, n.map(|n| json!(n))),
        ))
        .child(one_of(
            k,
            "The count starts again",
            &format!("{path}/per"),
            SPANS,
            kind["per"].as_str().unwrap_or(""),
        ))
        .child(pickers::switch(
            k,
            "A player has to take one before ending a turn",
            &key_of(&must),
            on,
            move |s| write(s, &must, (!on).then(|| json!(true))),
        ))
        .child(press(
            k,
            &format!("Remove {name}"),
            format!("{}-remove", key_of(&path)),
            false,
            move |s| {
                let mut rows = kinds(s);
                if at < rows.len() {
                    rows.remove(at);
                    let rows = (!rows.is_empty()).then(|| json!(rows));
                    rewrite(s, "turns/kinds", rows);
                }
            },
        ))
}

fn add_kind(s: &mut Studio) {
    let mut rows = kinds(s);
    let id = fresh(&rows, "kind");
    let label = format!("Kind {}", rows.len() + 1);
    rows.push(json!({"id": id, "label": label, "limit": 1}));
    rewrite(s, "turns/kinds", Some(json!(rows)));
}

fn phases(s: &Studio) -> Vec<Value> {
    let rows = read(s, "turns/phases");
    rows.as_array().cloned().unwrap_or_default()
}

/// How many phases at the start are only for the first round.
fn openings(rows: &[Value]) -> usize {
    rows.iter().take_while(|row| row["when"] == "first").count()
}

/// Keep these phases. A round with none is no round, so the book drops it.
fn keep(s: &mut Studio, mut rows: Vec<Value>) {
    // What only the first round has comes first. A round needs somewhere to begin,
    // so the phase after that is always played.
    let opening = openings(&rows).min(rows.len().saturating_sub(1));
    for row in rows.iter_mut().skip(opening) {
        if let Some(row) = row
            .as_object_mut()
            .filter(|row| row.get("when") == Some(&json!("first")))
        {
            row.remove("when");
        }
    }
    if let Some(first) = rows.get_mut(opening).and_then(Value::as_object_mut) {
        first.remove("when");
        if first.get("order").is_some_and(|order| order == "choosers") {
            first.remove("order");
        }
    }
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
fn order(k: &Kit, doc: &Value, phase: &Value, path: &str) -> El {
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
        if *id == "choosers" && phase["when"] != "chosen" && now != *id {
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
    let opposed = enedi_core::opponents::used(doc);
    for (id, name) in WHO {
        if *id == "opponents" && !opposed && who != *id {
            continue;
        }
        let (to, at_phase) = (format!("{path}/who"), path.clone());
        acts = acts.child(press(
            k,
            name,
            format!("{}-{id}", key_of(&to)),
            *id == who,
            move |s| {
                write(s, &to, Some(json!(id)));
                // Nobody waits for a turn here, so there is no order to keep.
                let parts: &[&str] = match *id {
                    "each" => &[],
                    "everyone" => &["order", "until", "after_pass", "opponents"],
                    _ => &["until", "after_pass", "actions", "opponents"],
                };
                for part in parts {
                    write(s, &format!("{at_phase}/{part}"), None);
                }
            },
        ));
    }
    let mut body = pickers::card(k, &format!("{}. {name}", at + 1), &key_of(&path)).child(typed(
        s,
        k,
        &format!("{path}/label"),
        "Name",
        name,
    ));
    let rounds = rows_of(&doc["turns"]["phases"])
        .cloned()
        .collect::<Vec<_>>();
    let opens = openings(&rounds) >= at;
    if !opens || at + 1 < rounds.len() {
        let now = phase["when"].as_str().unwrap_or("");
        body = body.child(one_of(
            k,
            "When it is played",
            &format!("{path}/when"),
            if opens { OPENING } else { WHEN },
            now,
        ));
        if now == "first" {
            body = body.child(paper::support(
                k,
                "Use it for what players settle before the game goes on, such as which cards they keep. Later rounds leave it out.",
            ));
        }
        if now == "chosen" {
            body = body.child(paper::support(
                k,
                "Add the step Change whose turn comes next to an action, and have it choose this phase. However many players choose it, it is played once. A rule can ask who chose it, to give them a bonus.",
            ));
        }
    }
    body = body.child(paper::label(k, "Who acts")).child(acts);
    if opposed && who == "each" {
        let (to, on) = (format!("{path}/opponents"), phase["opponents"] == true);
        body = body.child(pickers::switch(
            k,
            "Opponents take turns among the players",
            &key_of(&to),
            on,
            move |s| write(s, &to, (!on).then(|| json!(true))),
        ));
    }
    if who != "everyone" {
        body = body.child(order(k, doc, phase, &path));
    }
    if who == "each" {
        body = body.child(one_of(
            k,
            "It is over when",
            &format!("{path}/until"),
            UNTIL,
            phase["until"].as_str().unwrap_or(""),
        ));
    }
    let chosen = ids(&phase["actions"]);
    let (to, held) = (format!("{path}/actions"), chosen.clone());
    if who != "opponents" {
        body = body
            .child(chips(
                k,
                &to.clone(),
                "Only these actions",
                open,
                &chosen,
                "No player actions yet. Add one on the Engine page.",
                move |s, id| write(s, &to, toggle(&held, id)),
            ))
            .child(paper::support(
                k,
                "With none chosen, a player can take any action in this phase.",
            ));
    }
    if matches!(phase["until"].as_str(), Some("passed" | "in_a_row")) {
        let chosen = ids(&phase["after_pass"]);
        let (to, held) = (format!("{path}/after_pass"), chosen.clone());
        body = body.child(chips(
            k,
            &to.clone(),
            "Still open to a player who has passed",
            open,
            &chosen,
            "No player actions yet. Add one on the Engine page.",
            move |s, id| write(s, &to, toggle(&held, id)),
        ));
    }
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

fn set_up(s: &mut Studio, part: &str, value: Option<Value>) {
    keep_in(s, "setup", part, value);
}

/// Keep one part of a section. A book that says nothing in it keeps no section.
pub(super) fn keep_in(s: &mut Studio, section: &str, part: &str, value: Option<Value>) {
    let mut held = read(s, section);
    let steps: Vec<&str> = part.split('/').collect();
    put(&mut held, &steps, value);
    if let Some(parts) = held.as_object_mut() {
        parts.retain(|_, part| *part != json!({}) && *part != json!([]));
    }
    let kept = held.as_object().is_some_and(|parts| !parts.is_empty());
    rewrite(s, section, kept.then_some(held));
}

/// What a table needs before the first turn: players, variants and who starts.
fn start(s: &Studio, k: &Kit) -> El {
    let held = read(s, "setup");
    let number = |part: &'static str, label: &str| {
        let key = format!("play-setup-{part}");
        let now = held["players"][part].as_i64();
        pickers::number_opt(k, s, &key, label, now, 1..=20, true, move |s, n| {
            set_up(s, &format!("players/{part}"), n.map(|n| json!(n)));
        })
    };
    let first = held["first"].as_str().unwrap_or("seat");
    let mut who = row().w_full().gap(6.0).flex_wrap();
    for (id, name) in FIRST {
        let key = format!("play-setup-first-{id}");
        who = who.child(press(k, name, key, *id == first, move |s| {
            set_up(s, "first", (*id != "seat").then(|| json!(id)));
        }));
    }
    let mut body = pickers::card(k, "Before the first turn", "play-setup")
        .child(paper::support(
            k,
            "A table that does not fit is refused before anything is dealt.",
        ))
        .child(number("min", "Fewest players (empty for one)"))
        .child(number("max", "Most players (empty for no limit)"))
        .child(paper::label(k, "Who starts"))
        .child(who)
        .child(paper::label(k, "Variants"))
        .child(paper::support(
            k,
            "Another way to play the same game. Each opening deal under Card play can be for one variant, or for some numbers of players.",
        ));
    let variants: Vec<Value> = held["variants"].as_array().cloned().unwrap_or_default();
    for (at, variant) in variants.iter().enumerate() {
        let name = variant["label"].as_str().unwrap_or("");
        let path = format!("setup/variants/{at}/label");
        body = body.child(typed(s, k, &path, "Name", name)).child(press(
            k,
            &format!("Remove {name}"),
            format!("play-setup-variants-{at}-remove"),
            false,
            move |s| set_up(s, &format!("variants/{at}"), None),
        ));
    }
    body.child(press(
        k,
        "Add a variant",
        "play-setup-variants-add",
        false,
        move |s| {
            let mut rows = variants.clone();
            let id = fresh(&rows, "variant");
            let label = format!("Variant {}", rows.len() + 1);
            rows.push(json!({"id": id, "label": label}));
            set_up(s, "variants", Some(json!(rows)));
        },
    ))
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
    body = body.child(press(k, "Add a phase", "play-turns-add", true, add));
    if rows.is_empty() {
        return body.child(start(s, k));
    }
    let rows = kinds(s);
    body = body.child(paper::label(k, "Kinds of action"));
    if rows.is_empty() {
        body = body.child(paper::support(
            k,
            "A player can take as many actions as they like in a turn. Add a kind to set a limit, such as one main action and one small one.",
        ));
    }
    for at in 0..rows.len() {
        body = body.child(kind(s, k, &rows, at, &open));
    }
    body.child(press(
        k,
        "Add a kind of action",
        "play-turns-kinds-add",
        rows.is_empty(),
        add_kind,
    ))
    .child(start(s, k))
}
