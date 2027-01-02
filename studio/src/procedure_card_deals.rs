//! The Deals page: ready actions that deal cards, look at them and turn piles over.
//!
//! Each button adds an ordinary action, with the piles it needs. Its counts and
//! its steps are then changed like those of any other action.
use super::*;

/// What can be added: its key, its name and what it does.
const DEALS: &[(&str, &str, &str)] = &[
    (
        "deal",
        "Deal to everyone",
        "Each player gets five cards from the top of the deck.",
    ),
    (
        "look",
        "Look at the next cards",
        "A player alone sees the next three cards, keeps one and puts the others back on top in any order.",
    ),
    (
        "draft",
        "Draft from packs",
        "Each player gets a pack of five, picks a card in secret and passes the rest on, until the packs are empty.",
    ),
    (
        "swap",
        "Change a hand for a new one",
        "A player's hand goes back into the deck, the deck is shuffled, and they get five new cards.",
    ),
    (
        "bonus",
        "Draw with bonus cards",
        "A player draws a card, and another for each card that shows the first mark. Change the mark in the action.",
    ),
    (
        "turn",
        "Turn the discards over",
        "The discards become the deck again in the order they lie in, without a shuffle.",
    ),
];

/// The pile the cards start in.
pub(super) fn deck(doc: &mut Value) -> String {
    let full = rows_of(&doc["zones"])
        .filter(|row| row["owner"] != "personal")
        .max_by_key(|row| rows_of(&row["initial"]).count())
        .filter(|row| rows_of(&row["initial"]).next().is_some())
        .and_then(|row| row["id"].as_str().map(str::to_string));
    full.unwrap_or_else(|| pile(doc, "shared", "gm", "Deck", &[]))
}

fn first(count: i64) -> Value {
    json!({"first": {"lit": count}})
}

fn add(s: &mut Studio, kind: &str) {
    let Some((_, name, _)) = DEALS.iter().find(|row| row.0 == kind) else {
        return;
    };
    change(s, |doc| {
        let deck = deck(doc);
        let steps = if kind == "bonus" {
            let open = pile(doc, "shared", "public", "Discards", &[]);
            let more = icon_options(doc).into_iter().next().map(|(id, _)| id);
            json!([{"op": "pull", "as": "drawn", "from": deck, "to": open, "count": {"lit": 1},
                "more": more, "empty": "reshuffle", "reshuffle_from": open}])
        } else if kind == "turn" {
            let waste = pile(doc, "shared", "public", "Discards", &[]);
            json!([{"op": "send", "cards": {"all": true}, "from": waste, "to": deck,
                "turned": true}])
        } else {
            let hand = pile(doc, "personal", "owner", "Hand", &[]);
            match kind {
                "deal" => json!([{"op": "send", "cards": first(5), "from": deck, "to": hand,
                    "seat": "everyone"}]),
                "draft" => {
                    let pack = pile(doc, "personal", "owner", "Pack", &[]);
                    json!([
                        {"op": "send", "cards": first(5), "from": deck, "to": pack,
                            "seat": "everyone"},
                        {"op": "draft", "prompt": "Pick a card", "from": pack, "to": hand},
                    ])
                }
                "swap" => json!([
                    {"op": "send", "cards": {"all": true}, "from": hand, "to": deck},
                    {"op": "shuffle", "zone": deck, "into": deck},
                    {"op": "send", "cards": first(5), "from": deck, "to": hand},
                ]),
                _ => {
                    let seen = pile(doc, "personal", "owner", "Looking at", &[]);
                    let from = format!("zone.{seen}");
                    json!([
                        {"op": "send", "cards": first(3), "from": deck, "to": seen},
                        {"op": "select", "as": "kept", "prompt": "Which card do you keep?",
                            "from": from, "most": {"lit": 1}, "none": "skip"},
                        {"op": "send", "cards": {"picked": "kept"}, "from": seen, "to": hand},
                        {"op": "select", "as": "back", "from": from, "ordered": true,
                            "prompt": "Put these back. Pick the one to be drawn first, first.",
                            "least": {"ref": from, "reading": "count"}, "none": "skip"},
                        {"op": "send", "cards": {"picked": "back"}, "from": seen, "to": deck,
                            "at": "next"},
                    ])
                }
            }
        };
        groups::add_action(doc, &crate::model::slug(name), name, steps);
    });
}

pub(crate) fn page(s: &Studio, k: &Kit, doc: &Value) -> El {
    let body = col().w_full().min_w(0.0).gap(12.0);
    if rows_of(&doc["cards"]).next().is_none() {
        return body
            .child(paper::support(
                k,
                "Make the cards first, or add your own on the Cards tab.",
            ))
            .child(maker(s, k));
    }
    let mut body = body.child(paper::support(
        k,
        "Each of these adds an action you can change, with any pile it needs.",
    ));
    for (kind, name, does) in DEALS {
        body = body.child(
            pickers::card(k, name, &format!("play-deals-{kind}-card"))
                .child(paper::support(k, does))
                .child(press(
                    k,
                    &format!("Add: {name}"),
                    format!("play-deals-{kind}"),
                    false,
                    move |s| add(s, kind),
                )),
        );
    }
    body
}
