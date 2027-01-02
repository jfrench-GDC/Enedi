//! Going back: whether a table can return to an earlier moment, and who decides.
use super::endings::choose;
use super::*;
use enedi_core::moments;

/// When a moment is kept. The first two need turns.
const TIMES: &[(&str, &str)] = &[
    ("turn", "As each turn starts"),
    ("round", "As each round starts"),
    ("place", "On reaching a place"),
    ("step", "Only when an action says so"),
];
const AGREES: &[(&str, &str)] = &[
    ("everyone", "Every player"),
    ("most", "More than half the players"),
    ("host", "Whoever runs the table"),
];
const DICE: &[(&str, &str)] = &[("new", "They fall anew"), ("same", "They fall as before")];
const SECRETS: &[(&str, &str)] = &[
    ("known", "They still know it"),
    ("close", "There is no going back before it"),
];

fn faults(k: &Kit, doc: &Value) -> El {
    let found = moments::faults(doc);
    let mut body = col().w_full().gap(4.0);
    for (slot, (_, text)) in found.iter().enumerate() {
        let line = paper::support(k, &format!("Going back: {text}."));
        body = body.child(line.key(format!("play-moments-problem-{slot}")));
    }
    body
}

/// When the table keeps a moment. A book without turns is not offered them.
fn times(k: &Kit, doc: &Value) -> El {
    let now = moments::setting(doc, "at");
    let turns = enedi_core::turns::used(doc);
    let mut line = row().w_full().gap(6.0).flex_wrap();
    for (id, name) in TIMES {
        if matches!(*id, "turn" | "round") && !turns && *id != now {
            continue;
        }
        line = line.child(press(
            k,
            name,
            format!("play-moments-at-{id}"),
            *id == now,
            move |s| write(s, "moments/at", Some(json!(id))),
        ));
    }
    col()
        .w_full()
        .gap(6.0)
        .child(paper::label(k, "Keep a moment"))
        .child(line)
}

pub(super) fn page(s: &Studio, k: &Kit, doc: &Value) -> El {
    let on = moments::used(doc);
    let first = match enedi_core::turns::used(doc) {
        true => "turn",
        false => "place",
    };
    let body = col()
        .w_full()
        .gap(12.0)
        .child(faults(k, doc))
        .child(paper::support(
            k,
            "A table can go back to an earlier moment of the same game. The play it leaves behind is kept, so it can return to that too.",
        ))
        .child(pickers::switch(
            k,
            "This game can go back",
            "play-moments-on",
            on,
            move |s| write(s, "moments", (!on).then(|| json!({"at": first}))),
        ));
    if !on {
        return body;
    }
    let held = &doc["moments"];
    body.child(times(k, doc))
        .child(paper::support(
            k,
            "An action can also keep a moment with a step of its own, or close every moment before it once something cannot be taken back.",
        ))
        .child(pickers::number(
            k,
            s,
            "play-moments-keep",
            "How many are kept",
            moments::most(doc) as i64,
            1..=moments::MOST as i64,
            |s, value| write(s, "moments/keep", Some(json!(value))),
        ))
        .child(choose(k, "moments/agree", "Who has to agree", &held["agree"], AGREES))
        .child(choose(k, "moments/dice", "Dice after going back", &held["dice"], DICE))
        .child(paper::support(k, "Cards lie in the piles as they lay then."))
        .child(choose(
            k,
            "moments/secrets",
            "A fact that a player has learned since",
            &held["secrets"],
            SECRETS,
        ))
}
