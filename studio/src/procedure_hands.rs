//! Hands, matches and series: a game that is played in parts, on the Scoring page.
use super::endings::{choose, met};
use super::*;
use enedi_core::matches;

const PATH: &str = "scoring/series";
const OVER: &[(&str, &str)] = &[
    ("", "For a set number of them"),
    ("goal", "Until somebody has enough"),
    ("last", "Until one player is left"),
];
const BY: &[(&str, &str)] = &[("", "The points from each"), ("wins", "How many were won")];
const LEVEL: &[(&str, &str)] = &[
    ("", "They share the win"),
    ("again", "They play another"),
    ("nobody", "Nobody wins"),
];
const FIRST: &[(&str, &str)] = &[
    ("", "The next player round"),
    ("winner", "Whoever won"),
    ("loser", "Whoever came last"),
    ("same", "The same player"),
];

fn levels(s: &Studio) -> Vec<Value> {
    rows_of(&read(s, PATH)).cloned().collect()
}

fn keep(s: &mut Studio, rows: Vec<Value>) {
    rewrite(s, PATH, (!rows.is_empty()).then(|| json!(rows)));
}

fn add(s: &mut Studio, label: &str) {
    let mut rows = levels(s);
    let scored = rows_of(&read(s, "scoring/lines")).next().is_some();
    let mut row = json!({"label": label, "goal": 3});
    if !scored || !rows.is_empty() {
        row["by"] = json!("wins");
    }
    rows.push(row);
    keep(s, rows);
}

/// How many of this level are played, and who wins it.
fn level(s: &Studio, k: &Kit, doc: &Value, rows: &[Value], at: usize) -> El {
    let (held, path) = (&rows[at], format!("{PATH}/{at}"));
    let name = matches::label(held, at);
    let one = name.to_lowercase();
    let over = held["over"].as_str().unwrap_or("");
    let wins = held["by"] == "wins";
    let overs = if at == 0 { OVER } else { &OVER[..2] };
    let mut body = pickers::card(k, name, &key_of(&path))
        .child(typed(
            s,
            k,
            &format!("{path}/label"),
            "What one of them is called",
            held["label"].as_str().unwrap_or(""),
        ))
        .child(choose(
            k,
            &format!("{path}/over"),
            "Play goes on",
            &held["over"],
            overs,
        ));
    if over != "last" {
        let goal = format!("{path}/goal");
        let label = match (over, wins) {
            ("goal", true) => "Wins it takes",
            ("goal", false) => "Points it takes",
            _ => "How many",
        };
        body = body
            .child(choose(
                k,
                &format!("{path}/by"),
                "What counts",
                &held["by"],
                BY,
            ))
            .child(pickers::number(
                k,
                s,
                &key_of(&goal.clone()),
                label,
                held["goal"].as_i64().unwrap_or(1),
                1..=if over.is_empty() { 100 } else { 99_999 },
                move |s, value| write(s, &goal, Some(json!(value))),
            ));
        if over.is_empty() && wins {
            let (early, on) = (format!("{path}/early"), held["early"] == true);
            body = body.child(pickers::switch(
                k,
                "Stop once nobody can catch up",
                &key_of(&early),
                on,
                move |s| write(s, &early, (!on).then(|| json!(true))),
            ));
        }
        body = body.child(choose(
            k,
            &format!("{path}/level"),
            "When the best are level",
            &held["level"],
            LEVEL,
        ));
    }
    body = body.child(choose(
        k,
        &format!("{path}/first"),
        &format!("Who starts the next {one}"),
        &held["first"],
        FIRST,
    ));
    if at == 0 {
        let (out, on) = (format!("{path}/out"), held["out"] == "stay");
        let leaves = format!("{path}/leaves");
        body = body
            .child(met(
                s,
                k,
                doc,
                &leaves,
                &held["leaves"],
                "A player is out when",
            ))
            .child(pickers::switch(
                k,
                &format!("Whoever a rule takes out of a {one} stays out"),
                &key_of(&out),
                on,
                move |s| write(s, &out, (!on).then(|| json!("stay"))),
            ));
    }
    let title = format!("What stays for the next {one}");
    body = body
        .child(paper::label(k, &title))
        .child(paper::support(
            k,
            "Everything else goes back to how the game begins, and the cards are dealt again. What lasts between scenarios stays too.",
        ))
        .child(super::campaigns::stays(s, k, doc, &format!("{path}/keeps")));
    if at + 1 != rows.len() {
        return body;
    }
    body.child(row().w_full().child(press(
        k,
        &format!("Remove {one}"),
        format!("{}-remove", key_of(&path)),
        false,
        move |s| {
            let mut rows = levels(s);
            rows.pop();
            keep(s, rows);
        },
    )))
}

/// Play the game in hands, and those in matches. A game without them is one hand.
pub(super) fn part(s: &Studio, k: &Kit, doc: &Value) -> El {
    let rows = levels(s);
    let mut body = col()
        .w_full()
        .gap(12.0)
        .child(paper::section_title(k, "Hands and matches").pt(12.0));
    if rows_of(&doc["scoring"]["endings"]).next().is_none() && rows.is_empty() {
        return body.child(paper::support(
            k,
            "A game can be played in several hands. Add an ending first, so that a hand can be over.",
        ));
    }
    body = body.child(paper::support(
        k,
        match rows.is_empty() {
            true => "The game is over after one ending. Play it in hands to go on from there.",
            false => "Each ending above ends one hand. The last card here ends the game.",
        },
    ));
    for at in 0..rows.len() {
        body = body.child(level(s, k, doc, &rows, at));
    }
    let (words, label) = match rows.len() {
        0 => ("Play it in hands", "Hand"),
        1 => ("Play several matches", "Match"),
        2 => ("Play several series", "Series"),
        _ => return body,
    };
    body.child(press(
        k,
        words,
        "play-scoring-series-add",
        false,
        move |s| add(s, label),
    ))
}
