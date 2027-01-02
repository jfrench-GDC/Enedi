//! The same deal at several tables. An author turns it on at the end of the Scoring
//! page, because it compares what the scoring above it counts.
use super::endings::choose;
use super::*;
use enedi_core::linked_tables;

const SIDES: &[(&str, &str)] = &[("", "Each character"), ("team", "Each team")];
const SCORE: &[(&str, &str)] = &[
    ("", "How far ahead it is"),
    ("places", "How many tables it beats"),
    ("points", "The points themselves"),
];
const MISSING: &[(&str, &str)] = &[
    ("", "It is left out"),
    ("last", "It counts as the worst result"),
];
const RELEASE: &[(&str, &str)] = &[
    ("", "As soon as every table has finished"),
    ("gm", "When the GM opens them"),
];

fn yes(k: &Kit, path: &'static str, label: &str, on: bool) -> El {
    pickers::switch(k, label, &key_of(path), on, move |s| {
        write(s, path, (!on).then(|| json!(true)))
    })
}

pub(super) fn section(s: &Studio, k: &Kit, doc: &Value) -> El {
    let plan = read(s, "linked");
    let on = plan.is_object();
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .child(paper::section_title(k, "The same deal at several tables").pt(12.0))
        .child(paper::support(
            k,
            "Two or more groups play with the same cards and the same luck of the deal. Nobody sees another table’s result until all of them have finished.",
        ))
        .child(pickers::switch(
            k,
            "Compare several tables",
            "play-linked",
            on,
            move |s| write(s, "linked", (!on).then(|| json!({"tables": 2}))),
        ));
    if !on {
        return body;
    }
    let found = enedi_core::procedure_diagnose::diagnose(doc);
    let wrong = found.iter().filter(|row| row.path.starts_with("linked"));
    for (slot, row) in wrong.enumerate() {
        let line = paper::support(k, &format!("To do: {}", row.message));
        body = body.child(line.key(format!("play-linked-problem-{slot}")));
    }
    body = body.child(pickers::number(
        k,
        s,
        "play-linked-tables",
        "How many tables",
        plan["tables"].as_i64().unwrap_or(2),
        2..=linked_tables::MOST_TABLES,
        |s, n| write(s, "linked/tables", Some(json!(n))),
    ));
    if doc["table"]["teams"]
        .as_array()
        .is_some_and(|teams| !teams.is_empty())
        || plan["sides"] == "team"
    {
        body = body.child(choose(
            k,
            "linked/sides",
            "What is compared between the tables",
            &plan["sides"],
            SIDES,
        ));
    }
    body.child(choose(
        k,
        "linked/score",
        "What a result counts",
        &plan["score"],
        SCORE,
    ))
    .child(yes(
        k,
        "linked/rotate",
        "The same group takes another side at the next table",
        plan["rotate"] == true,
    ))
    .child(choose(
        k,
        "linked/missing",
        "If a table never finishes",
        &plan["missing"],
        MISSING,
    ))
    .child(choose(
        k,
        "linked/release",
        "Everybody sees the results",
        &plan["release"],
        RELEASE,
    ))
    .child(yes(
        k,
        "linked/correct",
        "The GM may correct a result, with a reason",
        plan["correct"] == true,
    ))
}
