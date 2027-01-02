//! The Scoring page: what scores, who wins, and when the game is over.
//!
//! It reads from top to bottom as a player would ask. A setting that only some
//! games need stays behind a button until it is wanted.
use super::*;

const SEEN: &[(&str, &str)] = &[
    ("", "While they play"),
    ("end", "When the game ends"),
    ("secret", "Never"),
];
const COMPARES: &[(&str, &str)] = &[
    ("at_least", "At least"),
    ("at_most", "At most"),
    ("exactly", "Exactly"),
];
const LEVEL_PRIZE: &[(&str, &str)] = &[
    ("", "Each gets the whole prize"),
    ("share", "They split it"),
    ("none", "They get nothing"),
];
const LAST: &[(&str, &str)] = &[
    ("", "Nothing, it ends at once"),
    ("round", "The rest of the round"),
    ("again", "That and one more round"),
    ("turn", "One last turn for everyone else"),
];
const GIVES: &[(&str, &str)] = &[
    ("score", "The best score wins"),
    ("those", "Whoever meets this wins"),
    ("others", "Whoever meets this loses"),
    ("won", "Everyone wins"),
    ("lost", "Everyone loses"),
    ("nobody", "Nobody wins"),
];

fn list(s: &Studio, name: &str) -> Vec<Value> {
    let rows = read(s, &format!("scoring/{name}"));
    rows.as_array().cloned().unwrap_or_default()
}

/// Keep a list of the scoring. A book with nothing left in it keeps no scoring.
fn keep(s: &mut Studio, name: &str, rows: Vec<Value>) {
    let path = format!("scoring/{name}");
    rewrite(s, &path, (!rows.is_empty()).then(|| json!(rows)));
    if ["lines", "endings"]
        .iter()
        .all(|name| list(s, name).is_empty())
    {
        rewrite(s, "scoring", None);
    }
}

fn append(s: &mut Studio, name: &str, row: Value) {
    let mut rows = list(s, name);
    rows.push(row);
    keep(s, name, rows);
}

/// Every number a player has, or the table has, and how many cards are in a pile.
fn numbers(doc: &Value) -> Vec<(Value, String)> {
    let mut out = Vec::new();
    for (rows, kind) in [("resources", "resource"), ("tracks", "track")] {
        for row in rows_of(&doc[rows]).filter(|row| row["each"] != true) {
            if let Some(id) = row["id"].as_str() {
                let label = row["label"].as_str().filter(|text| !text.is_empty());
                let count = json!({"ref": format!("{kind}.{id}")});
                out.push((count, label.unwrap_or(id).to_string()));
            }
        }
    }
    for row in rows_of(&doc["zones"]) {
        if let Some(id) = row["id"].as_str() {
            let label = row["label"].as_str().filter(|text| !text.is_empty());
            let count = json!({"ref": format!("zone.{id}"), "reading": "count"});
            out.push((count, format!("Cards in {}", label.unwrap_or(id))));
        }
    }
    out
}

/// Whether a number is one that a player sees and the others do not.
fn kept_to_one(doc: &Value, count: &Value) -> bool {
    let name = count["ref"].as_str().unwrap_or("");
    let (kind, id) = name.split_once('.').unwrap_or(("", ""));
    let list = match kind {
        "resource" => "resources",
        "track" => "tracks",
        _ => return false,
    };
    rows_of(&doc[list]).any(|row| row["id"] == id && row["visibility"] == "owner")
}

/// Choose the number a row counts.
fn count(k: &Kit, doc: &Value, path: &str, label: &str, held: &Value) -> El {
    let numbers = numbers(doc);
    let id = |count: &Value| count["ref"].as_str().unwrap_or("").to_string();
    let named: Vec<(String, String)> = numbers
        .iter()
        .map(|(count, name)| (id(count), name.clone()))
        .collect();
    let to = format!("{path}/count");
    let now = match held.is_null() || held["ref"].is_string() {
        true => id(held),
        // A sum written elsewhere stays in view, and choosing a number replaces it.
        false => String::new(),
    };
    let body = chips(
        k,
        &to.clone(),
        label,
        &named,
        &[now],
        "Players have no numbers yet. Add one on the Tracks tab.",
        move |s, picked| {
            let count = numbers.iter().find(|(count, _)| count["ref"] == picked);
            if let Some((count, _)) = count {
                write(s, &to, Some(count.clone()));
            }
        },
    );
    if held.is_object() && !held["ref"].is_string() {
        return col()
            .w_full()
            .gap(4.0)
            .child(body)
            .child(paper::support(k, "This counts a sum from the rules."));
    }
    body
}

/// One choice of several, where the first often stands for nothing written.
pub(super) fn choose(
    k: &Kit,
    path: &str,
    label: &str,
    held: &Value,
    list: &'static [(&'static str, &'static str)],
) -> El {
    let now = held.as_str().unwrap_or(list[0].0);
    let mut line = row().w_full().gap(6.0).flex_wrap();
    for (id, name) in list {
        let to = path.to_string();
        let slot = if id.is_empty() { "plain" } else { id };
        line = line.child(press(
            k,
            name,
            format!("{}-{slot}", key_of(path)),
            *id == now,
            move |s| write(s, &to, (!id.is_empty()).then(|| json!(id))),
        ));
    }
    col()
        .w_full()
        .gap(6.0)
        .child(paper::label(k, label))
        .child(line)
}

/// What has to be true, each on a line of its own.
pub(super) fn needs(s: &Studio, k: &Kit, doc: &Value, path: &str, row_: &Value, words: &str) -> El {
    met(s, k, doc, &format!("{path}/needs"), &row_["needs"], words)
}

/// The same for a list kept under any name.
pub(super) fn met(s: &Studio, k: &Kit, doc: &Value, path: &str, held: &Value, words: &str) -> El {
    let mut body = col().w_full().gap(8.0);
    let rows: Vec<Value> = rows_of(held).cloned().collect();
    for (slot, need) in rows.iter().enumerate() {
        let at = format!("{path}/{slot}");
        let than = format!("{at}/than");
        let (gone, list) = (rows.clone(), path.to_string());
        body = body.child(
            nested()
                .child(count(k, doc, &at, words, &need["count"]))
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .flex_wrap()
                        .items_end()
                        .child(choose(k, &format!("{at}/is"), "Is", &need["is"], COMPARES).w(300.0))
                        .child(pickers::number(
                            k,
                            s,
                            &key_of(&than),
                            "This many",
                            need["than"].as_i64().unwrap_or(0),
                            -9999..=99_999,
                            {
                                let than = than.clone();
                                move |s, value| write(s, &than, Some(json!(value)))
                            },
                        ))
                        .child(press(
                            k,
                            "Take this out",
                            format!("{}-remove", key_of(&at)),
                            false,
                            move |s| {
                                let mut rows = gone.clone();
                                rows.remove(slot);
                                rewrite(s, &list, (!rows.is_empty()).then(|| json!(rows)));
                            },
                        )),
                ),
        );
    }
    let to = format!("{path}/{}", rows.len());
    let first = numbers(doc).first().map(|(count, _)| count.clone());
    let Some(first) = first else {
        return body;
    };
    body.child(row().w_full().child(press(
        k,
        if rows.is_empty() {
            words
        } else {
            "And only when"
        },
        format!("{}-add", key_of(path)),
        false,
        move |s| {
            write(
                s,
                &to,
                Some(json!({"count": first, "is": "at_least", "than": 1})),
            );
        },
    )))
}

/// Move a row, or take it out.
fn order(k: &Kit, name: &'static str, at: usize, many: usize, title: &str) -> El {
    let path = key_of(&format!("scoring/{name}/{at}"));
    let mut line = row().w_full().gap(8.0).flex_wrap();
    for (words, id, to) in [
        ("Earlier", "up", at.checked_sub(1)),
        ("Later", "down", Some(at + 1).filter(|to| *to < many)),
    ] {
        if let Some(to) = to {
            line = line.child(press(k, words, format!("{path}-{id}"), false, move |s| {
                let mut rows = list(s, name);
                if to < rows.len() {
                    rows.swap(at, to);
                    keep(s, name, rows);
                }
            }));
        }
    }
    line.child(press(
        k,
        &format!("Remove {title}"),
        format!("{path}-remove"),
        false,
        move |s| {
            let mut rows = list(s, name);
            if at < rows.len() {
                rows.remove(at);
                keep(s, name, rows);
            }
        },
    ))
}

/// Points for each one, or a prize for having the most.
fn worth(s: &Studio, k: &Kit, path: &str, line: &Value) -> El {
    let prizes: Vec<i64> = rows_of(&line["most"]).filter_map(Value::as_i64).collect();
    let most = !prizes.is_empty();
    let mut ways = row().w_full().gap(6.0).flex_wrap();
    for (id, name, on) in [
        ("each", "Points for each one", !most),
        (
            "most",
            "A prize for the most",
            most && line["fewest"] != true,
        ),
        (
            "fewest",
            "A prize for the fewest",
            most && line["fewest"] == true,
        ),
    ] {
        let (to, prizes) = (path.to_string(), prizes.clone());
        ways = ways.child(press(
            k,
            name,
            format!("{}-pays-{id}", key_of(path)),
            on,
            move |s| {
                let prizes = if prizes.is_empty() {
                    vec![3]
                } else {
                    prizes.clone()
                };
                let (worth, most) = match id {
                    "each" => (Some(json!(1)), None),
                    _ => (None, Some(json!(prizes))),
                };
                if id == "each" {
                    write(s, &format!("{to}/level"), None);
                }
                write(s, &format!("{to}/worth"), worth);
                write(s, &format!("{to}/most"), most);
                let fewest = (id == "fewest").then(|| json!(true));
                write(s, &format!("{to}/fewest"), fewest);
            },
        ));
    }
    let mut body = col()
        .w_full()
        .gap(8.0)
        .child(paper::label(k, "How it pays"))
        .child(ways);
    if !most {
        let to = format!("{path}/worth");
        return body.child(pickers::number(
            k,
            s,
            &key_of(&to.clone()),
            "Points",
            line["worth"].as_i64().unwrap_or(1),
            -9999..=9999,
            move |s, value| write(s, &to, Some(json!(value))),
        ));
    }
    let mut boxes = row().w_full().gap(8.0).flex_wrap();
    for (slot, name) in ["First", "Second", "Third", "Fourth"].iter().enumerate() {
        if slot > prizes.len() {
            break;
        }
        let (to, held) = (format!("{path}/most"), prizes.clone());
        boxes = boxes.child(pickers::number_opt(
            k,
            s,
            &format!("{}-{slot}", key_of(&to)),
            name,
            prizes.get(slot).copied(),
            -9999..=9999,
            slot > 0,
            move |s, value| {
                let mut next = held.clone();
                match value {
                    Some(value) if slot < next.len() => next[slot] = value,
                    Some(value) => next.push(value),
                    None => next.truncate(slot.max(1)),
                }
                write(s, &to, Some(json!(next)));
            },
        ));
    }
    body = body.child(boxes);
    body.child(choose(
        k,
        &format!("{path}/level"),
        "When players are level",
        &line["level"],
        LEVEL_PRIZE,
    ))
}

fn line_card(s: &Studio, k: &Kit, doc: &Value, rows: &[Value], at: usize) -> El {
    let (line, path) = (&rows[at], format!("scoring/lines/{at}"));
    let name = line["label"].as_str().unwrap_or("");
    let mut body = pickers::card(k, name, &key_of(&path))
        .child(typed(s, k, &format!("{path}/label"), "Name", name))
        .child(count(k, doc, &path, "What it counts", &line["count"]))
        .child(worth(s, k, &path, line))
        .child(needs(s, k, doc, &path, line, "Only score it when"))
        .child(choose(
            k,
            &format!("{path}/shown"),
            "Other players see it",
            &line["shown"],
            SEEN,
        ));
    let own = line["shown"].is_null() && kept_to_one(doc, &line["count"]);
    if own {
        body = body.child(paper::support(
            k,
            "Only its own player sees this number now. The score will show it to everyone.",
        ));
    }
    let to = format!("{path}/group");
    let on = line["group"].is_string();
    let to_switch = to.clone();
    body = body.child(pickers::switch(
        k,
        "Only the best of a group counts",
        &format!("{}-on", key_of(&to)),
        on,
        move |s| rewrite(s, &to_switch, (!on).then(|| json!("Goals"))),
    ));
    if on {
        let held = line["group"].as_str().unwrap_or("");
        body = body
            .child(typed(s, k, &to, "Group", held))
            .child(paper::support(
                k,
                "Of the lines that share this name, a player scores only the best one.",
            ));
    }
    body.child(order(k, "lines", at, rows.len(), name))
}

fn winner(s: &Studio, k: &Kit, doc: &Value) -> El {
    const WINS: &[(&str, &str)] = &[("", "The most points"), ("low", "The fewest points")];
    const LEVEL: &[(&str, &str)] = &[("", "They share the win"), ("nobody", "Nobody wins")];
    let scoring = read(s, "scoring");
    let ties = list(s, "ties");
    let mut body = col().w_full().gap(12.0).child(choose(
        k,
        "scoring/wins",
        "Who wins",
        &scoring["wins"],
        WINS,
    ));
    for (at, tie) in ties.iter().enumerate() {
        let path = format!("scoring/ties/{at}");
        let title = format!("Tie-break {}", at + 1);
        let low = format!("{path}/low");
        let on = tie["low"] == true;
        let name = tie["label"].as_str().unwrap_or("");
        body = body.child(
            pickers::card(k, &title, &key_of(&path))
                .child(typed(
                    s,
                    k,
                    &format!("{path}/label"),
                    "What players call it",
                    name,
                ))
                .child(count(k, doc, &path, "Whoever is ahead on", &tie["count"]))
                .child(pickers::switch(
                    k,
                    "The fewest is ahead",
                    &key_of(&low),
                    on,
                    move |s| write(s, &low, (!on).then(|| json!(true))),
                ))
                .child(order(k, "ties", at, ties.len(), &title.to_lowercase())),
        );
    }
    let first = numbers(doc).first().cloned();
    if let Some((count, name)) = first {
        body = body.child(press(
            k,
            "Add a tie-break",
            "play-scoring-ties-add",
            false,
            move |s| {
                let row = json!({"label": name.to_lowercase(), "count": count});
                append(s, "ties", row);
            },
        ));
    }
    body.child(choose(
        k,
        "scoring/level",
        if ties.is_empty() {
            "When players are level"
        } else {
            "When they are still level"
        },
        &scoring["level"],
        LEVEL,
    ))
}

fn ending_card(s: &Studio, k: &Kit, doc: &Value, rows: &[Value], at: usize) -> El {
    const WHO: &[(&str, &str)] = &[("", "Any one player"), ("everyone", "Every player")];
    let (ending, path) = (&rows[at], format!("scoring/endings/{at}"));
    let name = ending["label"].as_str().unwrap_or("");
    let round = format!("{path}/round");
    let mut body = pickers::card(k, &format!("{}. {name}", at + 1), &key_of(&path))
        .child(typed(
            s,
            k,
            &format!("{path}/label"),
            "What players read",
            name,
        ))
        .child(pickers::number_opt(
            k,
            s,
            &key_of(&round.clone()),
            "After round",
            ending["round"].as_i64(),
            1..=999,
            true,
            move |s, value| write(s, &round, value.map(|value| json!(value))),
        ))
        .child(needs(s, k, doc, &path, ending, "Only when"));
    if rows_of(&ending["needs"]).next().is_some() {
        body = body.child(choose(
            k,
            &format!("{path}/who"),
            "Who has to meet it",
            &ending["who"],
            WHO,
        ));
    }
    let turns = !doc["turns"].is_null();
    let last = &LAST[..if turns { LAST.len() } else { LAST.len() - 1 }];
    body = body.child(choose(
        k,
        &format!("{path}/last"),
        "What is still played",
        &ending["last"],
        last,
    ));
    let scored = rows_of(&doc["scoring"]["lines"]).next().is_some();
    let gives = match scored || ending["gives"] == "score" {
        true => GIVES,
        false => &GIVES[1..],
    };
    body.child(choose(
        k,
        &format!("{path}/gives"),
        "What it comes to",
        &ending["gives"],
        gives,
    ))
    .child(order(k, "endings", at, rows.len(), name))
}

/// What the check found wrong here, each beside a way to it.
fn faults(k: &Kit, doc: &Value) -> El {
    let found = enedi_core::procedure_diagnose::diagnose(doc);
    let mut body = col().w_full().gap(4.0);
    for (slot, row) in found
        .iter()
        .filter(|row| row.path.starts_with("scoring"))
        .enumerate()
        .take(8)
    {
        let steps: Vec<&str> = row.path.split('.').collect();
        let place = match steps.as_slice() {
            ["scoring", "series", at, ..] => {
                let at = at.parse::<usize>().unwrap_or(0);
                let level = &doc["scoring"]["series"][at];
                enedi_core::matches::label(level, at).to_string()
            }
            ["scoring", list, at, ..] => {
                let rows = &doc["scoring"][*list];
                let at = at.parse::<usize>().unwrap_or(0);
                let name = rows[at]["label"].as_str().unwrap_or("");
                match *list {
                    "ties" => format!("Tie-break {}", at + 1),
                    _ => name.to_string(),
                }
            }
            _ => "Scoring".into(),
        };
        body = body.child(
            paper::support(k, &format!("{place}: {}", row.message))
                .key(format!("play-scoring-problem-{slot}")),
        );
    }
    body
}

pub(super) fn page(s: &Studio, k: &Kit, doc: &Value) -> El {
    let (lines, endings) = (list(s, "lines"), list(s, "endings"));
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .child(faults(k, doc))
        .child(paper::section_title(k, "What scores"))
        .child(paper::support(
            k,
            "Players see the score on the table, and where each point came from.",
        ));
    for at in 0..lines.len() {
        body = body.child(line_card(s, k, doc, &lines, at));
    }
    let first = numbers(doc).first().cloned();
    body = match first {
        Some((count, _)) => body.child(press(
            k,
            "Add something that scores",
            "play-scoring-lines-add",
            lines.is_empty(),
            move |s| {
                let rows = list(s, "lines");
                let label = format!("Score {}", rows.len() + 1);
                let id = fresh(&rows, "score");
                append(
                    s,
                    "lines",
                    json!({"id": id, "label": label, "count": count, "worth": 1}),
                );
            },
        )),
        None => body.child(paper::support(
            k,
            "Players have no numbers yet. Add one on the Tracks tab, and it can score here.",
        )),
    };
    if !lines.is_empty() {
        body = body.child(winner(s, k, doc));
    }
    body = body
        .child(paper::section_title(k, "When the game ends").pt(12.0))
        .child(paper::support(
            k,
            if endings.is_empty() {
                "The game goes on until an action ends it. Add an ending to have the table do it."
            } else {
                "When one action meets several of these, the first in the list decides. Only one higher in the list cuts a last round short."
            },
        ));
    for at in 0..endings.len() {
        body = body.child(ending_card(s, k, doc, &endings, at));
    }
    body = body.child(press(
        k,
        "Add an ending",
        "play-scoring-endings-add",
        endings.is_empty() && !lines.is_empty(),
        move |s| {
            let rows = list(s, "endings");
            let label = format!("Ending {}", rows.len() + 1);
            let id = fresh(&rows, "ending");
            let scored = !list(s, "lines").is_empty();
            let gives = if scored { "score" } else { "those" };
            append(
                s,
                "endings",
                json!({"id": id, "label": label, "round": 5, "gives": gives}),
            );
        },
    ));
    body.child(super::hands::part(s, k, doc))
}
