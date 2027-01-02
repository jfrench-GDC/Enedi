//! M13. Cards and dice in one check, draws that go on, and where each card came from.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, published, refused_publication, resource, Project,
};
use crate::table::*;

fn two_seats(book: &Value) -> Project {
    let seats = ["ada", "bo"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn shared(id: &str, seen: &str, cards: Value) -> Value {
    json!({"id": id, "owner": "shared", "visibility": seen, "initial": cards})
}

fn counted(name: &str, icon: &str) -> Value {
    json!({"picked": name, "do": "sum", "of": {"item": format!("icon.{icon}")}})
}

/// A blow is a die and the cards drawn for it. `deck` is in the order it is drawn.
fn forge(deck: Value, pull: Value) -> Value {
    let card = |id: &str, icons: Value| json!({"id": id, "label": capital(id), "icons": icons});
    let pull = merged(
        json!({"op": "pull", "as": "drawn", "from": "deck", "to": "spent",
        "more": "spark", "stop": "ash", "empty": "stop"}),
        pull,
    );
    let plain = calc("eq", json!([{"item": "bonus"}, 0]), json!({}));
    let asked = json!({"op": "gather", "as": "asked", "from": "list.drawn", "where": plain});
    let blank = calc(
        "gte",
        json!([{"picked": "asked", "do": "sum", "of": {"item": "icon.blank"}}, 1]),
        json!({}),
    );
    let low = calc(
        "lte",
        json!([{"read": "die", "reading": "sum"}, 6]),
        json!({}),
    );
    let miss = json!({"all": [low, blank]});
    book(
        "forge",
        json!([
            action(
                "strike",
                json!([
                    {"op": "roll", "as": "die", "sides": 6, "count": {"lit": 1}, "mode": "sum"},
                    pull, asked,
                    branch(miss, json!([adjust("misses", 1, json!({}))]),
                        json!([adjust("heat", counted("drawn", "heat"), json!({}))])),
                ]),
                json!({})
            ),
            action(
                "test-twice",
                json!([
                    {"op": "pull", "as": "first", "from": "deck", "to": "spent", "more": "spark",
                        "stop": "ash", "empty": "stop"},
                    {"op": "pull", "as": "second", "from": "deck", "to": "spent", "empty": "stop"},
                    adjust("heat", counted("first", "heat"), json!({})),
                    adjust("misses", counted("second", "spark"), json!({})),
                ]),
                json!({})
            ),
        ]),
        json!({
            "resources": [resource("heat", 0, 20, "personal", json!({})),
                resource("misses", 0, 20, "personal", json!({}))],
            "cards": [card("spark", json!({"spark": 1, "heat": 1})), card("ash", json!({"ash": 1})),
                card("coal", json!({"heat": 3})), card("blank", json!({"blank": 1}))],
            "zones": [shared("deck", "gm", deck), shared("spent", "public", json!([]))],
        }),
    )
}

#[test]
fn two_that_go_on_one_that_stops_and_one_to_compare_are_four_cards() {
    let deck = json!(["spark", "spark", "ash", "spark", "coal", "blank"]);
    let table = two_seats(&forge(deck, json!({})));
    table.play("test-twice", "ada", json!({}));
    let drawn = json!(["spark", "spark", "ash", "spark"]);
    assert_eq!(table.zone("spent", "ada"), drawn);
    assert_eq!(table.balance("heat", "ada"), 2);
    assert_eq!(table.balance("misses", "ada"), 1);
    // After a restart the next card is the one that was next.
    table.reload();
    table.play("strike", "bo", json!({}));
    assert_eq!(table.balance("heat", "bo"), 3);
    table.proof();
}

#[test]
fn a_blank_that_came_as_a_bonus_is_no_miss() {
    let first = two_seats(&forge(json!(["blank", "coal"]), json!({})));
    first.play("strike", "ada", json!({}));
    assert_eq!(first.balance("misses", "ada"), 1);
    first.proof();
    let bonus = two_seats(&forge(json!(["spark", "blank", "coal"]), json!({})));
    bonus.play("strike", "ada", json!({}));
    assert_eq!(bonus.balance("misses", "ada"), 0);
    assert_eq!(bonus.balance("heat", "ada"), 1);
    bonus.proof();
}

#[test]
fn an_empty_deck_stops_refuses_or_is_shuffled_again() {
    let again = json!({"empty": "reshuffle", "reshuffle_from": "spent"});
    let table = two_seats(&forge(json!(["spark", "spark"]), again));
    // Cards on their way do not come round again, so a chain of sparks ends.
    table.play("strike", "ada", json!({}));
    assert_eq!(table.zone("spent", "ada"), json!(["spark", "spark"]));
    table.play("strike", "ada", json!({}));
    assert_eq!(table.balance("heat", "ada"), 4);
    table.proof();

    let table = two_seats(&forge(json!(["spark"]), json!({"empty": "refuse"})));
    table.refuse("strike", "ada", json!({}));
    assert_eq!(table.zone("spent", "ada"), json!([]));

    let mut silent = forge(json!(["spark"]), json!({}));
    let step = &mut silent["procedures"]["procedures"][0]["steps"][1];
    step.as_object_mut().unwrap().remove("empty");
    let why = text(refused_publication(&silent));
    assert!(
        why.contains("say what happens when no card is left"),
        "{why}"
    );
}
