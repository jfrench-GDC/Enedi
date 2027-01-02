//! M13. Cards used part by part, and cards that push each other along numbered places.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, calc, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;
use crate::written::construct;

fn two_seats(book: &Value) -> Project {
    let seats = ["ada", "bo"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn part(id: &str, label: &str, steps: Value, more: Value) -> Value {
    construct(id, label, steps, more)
}

fn own(id: &str, seen: &str, cards: &[&str]) -> Value {
    json!({"id": id, "owner": "personal", "visibility": seen, "initial": cards})
}

fn number(id: &str, high: i64) -> Value {
    resource(id, 0, high, "personal", json!({}))
}

/// Two cards are played together: the top of one and the bottom of the other.
fn burrow(perform: Value) -> Value {
    let side = |id: &str, label: &str, does: &str, more: Value| {
        merged(json!({"id": id, "label": label, "does": does}), more)
    };
    let way = json!({"op": "choice", "as": "far", "type": "number", "prompt": "How far?",
        "options": [{"id": "near", "label": "Near", "value": 1}, {"id": "far", "label": "Far", "value": 3}]});
    let weak = calc("lt", json!([{"ref": "resource.dirt"}, 4]), json!({}));
    let pick = json!({"op": "select", "as": "pair", "prompt": "Which two cards?",
        "from": "zone.hand", "least": {"lit": 2}, "most": {"lit": 2}});
    let perform = merged(
        json!({"op": "perform", "cards": {"picked": "pair"}, "from": "hand", "to": "spent",
            "differ": true}),
        perform,
    );
    book(
        "burrow",
        json!([
            action("play-two", json!([pick, perform]), json!({})),
            part(
                "dig",
                "Dig",
                json!([adjust("dirt", 4, json!({}))]),
                json!({})
            ),
            part(
                "run",
                "Run",
                json!([way, adjust("steps", ref_to("far"), json!({}))]),
                json!({})
            ),
            part(
                "hide",
                "Hide",
                json!([adjust("steps", 5, json!({}))]),
                json!({"available": weak})
            ),
            part(
                "rest",
                "Rest",
                json!([adjust("dirt", 1, json!({}))]),
                json!({})
            ),
        ]),
        json!({
            "resources": [number("dirt", 20), number("steps", 20)],
            "cards": [
                {"id": "mole", "label": "Mole", "sides": [
                    side("top", "Claws", "dig", json!({})), side("bottom", "Scurry", "run", json!({}))]},
                {"id": "otter", "label": "Otter", "sides": [
                    side("top", "Splash", "dig", json!({})),
                    side("bottom", "Dive", "hide", json!({"to": "gone"}))]},
                {"id": "newt", "label": "Newt"},
            ],
            "zones": [own("hand", "owner", &["mole", "otter", "newt"]),
                own("spent", "public", &[]), own("gone", "public", &[])],
        }),
    )
}

fn begin(table: &Project, seat: &str) {
    table.play("play-two", seat, json!({}));
    table.pick(&["mole", "otter"], seat);
}

fn open(table: &Project, seat: &str) -> Vec<String> {
    let answers = table.answers(seat);
    let answers = answers.as_object().into_iter().flatten();
    answers.map(|(name, _)| name.clone()).collect()
}

fn has(table: &Project, seat: &str) -> (i64, i64) {
    let held = |id: &str| table.balance(id, seat).as_i64().unwrap();
    (held("dirt"), held("steps"))
}

#[test]
fn the_top_of_one_card_goes_with_the_bottom_of_another_in_either_order() {
    let table = two_seats(&burrow(json!({})));
    begin(&table, "ada");
    assert_eq!(
        open(&table, "ada"),
        [
            "Mole: Claws",
            "Mole: Scurry",
            "Otter: Splash",
            "Otter: Dive"
        ]
    );
    // The hand is hidden, and so is the question about it.
    for name in ["Mole", "mole", "Otter", "Claws"] {
        let seen = table.view("bo")["pause"].to_string();
        assert!(!seen.contains(name), "Bo reads {name}: {seen}");
    }
    let claws = table.answers("ada")["Mole: Claws"].clone();
    let splash = table.answers("ada")["Otter: Splash"].clone();
    table.refuse(claws.s(), "bo", json!({}));
    table.reload();
    // The card that leads is used first, and only the other half stays open.
    table.answer("Mole: Scurry", "ada");
    table.reload();
    assert_eq!(open(&table, "ada"), ["Near", "Far"]);
    table.refuse(claws.s(), "ada", json!({}));
    table.answer("Far", "ada");
    assert_eq!(open(&table, "ada"), ["Otter: Splash"]);
    assert_eq!(table.zone("spent", "ada"), json!(["mole"]));
    table.refuse(claws.s(), "ada", json!({}));
    table.reload();
    table.answer("Otter: Splash", "ada");
    table.refuse(splash.s(), "ada", json!({}));
    assert_eq!(has(&table, "ada"), (4, 3));
    assert_eq!(table.zone("spent", "ada"), json!(["mole", "otter"]));
    assert_eq!(table.zone("hand", "ada"), json!(["newt"]));

    // The same halves with the other card in the lead come to the same.
    begin(&table, "bo");
    table.answer("Otter: Splash", "bo");
    table.answer("Mole: Scurry", "bo");
    table.answer("Far", "bo");
    assert_eq!(has(&table, "bo"), (4, 3));
    table.proof();
}

#[test]
fn a_part_that_has_become_impossible_is_left_out_or_replaced() {
    let table = two_seats(&burrow(json!({})));
    begin(&table, "ada");
    // Digging first leaves too much dirt to hide, so the otter does nothing and goes.
    table.answer("Mole: Claws", "ada");
    assert!(open(&table, "ada").is_empty());
    assert_eq!(has(&table, "ada"), (4, 0));
    assert_eq!(table.zone("spent", "ada"), json!(["mole", "otter"]));
    // The other way round it can hide, and that part sends the card elsewhere.
    begin(&table, "bo");
    table.answer("Otter: Dive", "bo");
    table.answer("Mole: Claws", "bo");
    assert_eq!(has(&table, "bo"), (4, 5));
    assert_eq!(table.zone("gone", "bo"), json!(["otter"]));
    table.proof();

    let table = two_seats(&burrow(json!({"instead": "rest", "skip": true})));
    begin(&table, "ada");
    table.answer("Mole: Claws", "ada");
    assert_eq!(
        open(&table, "ada"),
        ["Otter, Dive: Rest", "Use no more cards"]
    );
    table.reload();
    table.answer("Otter, Dive: Rest", "ada");
    assert_eq!(has(&table, "ada"), (5, 0));
    begin(&table, "bo");
    table.answer("Use no more cards", "bo");
    assert_eq!(has(&table, "bo"), (0, 0));
    assert_eq!(table.zone("hand", "bo"), json!(["newt"]));
    table.proof();

    let why = text(refused_publication(&burrow(json!({"instead": "fly"}))));
    assert!(why.contains("choose an action this book has"), "{why}");
}

/// A row of four places of each player's own. A tile goes in at the first and pushes the
/// others on. What drops off the end comes back to the hand.
fn queue() -> Value {
    let tile = |id: &str, left: &str, right: &str| {
        json!({"id": id, "label": capital(id), "sides": [
            {"id": "left", "icons": {left: 1}}, {"id": "right", "icons": {right: 1}}]})
    };
    let which = json!({"op": "choice", "as": "tile", "type": "card", "prompt": "Which tile?",
        "options": [{"id": "any", "each": "zone.hand"}]});
    let place = json!({"op": "choice", "as": "at", "type": "number", "prompt": "Where?",
        "options": [{"id": "one", "label": "One", "value": 1}, {"id": "two", "label": "Two", "value": 2},
            {"id": "nine", "label": "Nine", "value": 9}]});
    let fit = |icon: &str| json!({"ref": "zone.belt", "reading": "joined", "at": {"lit": icon}});
    book(
        "belt",
        json!([
            action(
                "place",
                json!([which, place, {"op": "slide", "of": "belt", "card": ref_to("tile"),
                    "from": "hand", "at": ref_to("at"), "as": "fell"},
                    adjust("fallen", ref_to("fell"), json!({}))]),
                json!({})
            ),
            action(
                "wait",
                json!([{"op": "slide", "of": "belt", "way": "up", "by": {"lit": 2}}]),
                json!({})
            ),
            action(
                "count",
                json!([
                    {"op": "adjust", "resource": "red", "set": fit("red")},
                    {"op": "adjust", "resource": "blue", "set": fit("blue")}]),
                json!({})
            ),
        ]),
        json!({
            "resources": [number("red", 9), number("blue", 9), number("fallen", 9)],
            "cards": [tile("ant", "red", "blue"), tile("bee", "red", "red"), tile("cub", "blue", "red"),
                tile("doe", "blue", "blue")],
            "zones": [own("hand", "owner", &["ant", "bee", "cub", "doe"]), own("belt", "public", &[])],
            "offers": [{"id": "belt", "label": "Belt", "pile": "belt", "size": 3, "stay": true,
                "out": "hand"}],
        }),
    )
}

fn belt(table: &Project, seat: &str) -> Vec<(String, i64)> {
    let cards = table.zone("belt", seat);
    let cards = cards.as_array().into_iter().flatten();
    cards
        .map(|card| (text(&card["id"]), card["slot"].as_i64().unwrap()))
        .collect()
}

#[test]
fn a_tile_pushes_the_others_on_and_what_falls_off_comes_back() {
    let table = two_seats(&queue());
    let place = |tile: &str, at: &str| {
        table.play("place", "ada", json!({}));
        table.answer(tile, "ada");
        table.reload();
        table.answer(at, "ada");
    };
    let row = |id: &str, at: i64| (id.to_string(), at);
    place("Ant", "One");
    place("Bee", "One");
    place("Cub", "Two");
    assert_eq!(
        belt(&table, "ada"),
        [row("bee", 1), row("cub", 2), row("ant", 3)]
    );
    assert!(belt(&table, "bo").is_empty(), "each player has a line");
    // The bee ends red and the cub begins blue. The cub ends red, as the ant begins.
    table.play("count", "ada", json!({}));
    assert_eq!(
        (table.balance("red", "ada"), table.balance("blue", "ada")),
        (json!(1), json!(0))
    );
    place("Doe", "Two");
    assert_eq!(
        belt(&table, "ada"),
        [row("bee", 1), row("doe", 2), row("cub", 3)]
    );
    assert_eq!(table.zone("hand", "ada"), json!(["ant"]));
    assert_eq!(table.balance("fallen", "ada"), 1);

    // A place the line does not have changes nothing.
    table.play("place", "ada", json!({}));
    table.answer("Ant", "ada");
    let nine = table.answers("ada")["Nine"].clone();
    table.refuse(nine.s(), "ada", json!({}));
    table.answer("One", "ada");
    table.play("wait", "ada", json!({}));
    table.reload();
    assert_eq!(belt(&table, "ada"), [row("ant", 3)]);
    assert_eq!(table.zone("hand", "ada"), json!(["cub", "doe", "bee"]));
    table.proof();
}

#[test]
fn a_line_that_cannot_work_is_not_published() {
    let mut gone = queue();
    gone["procedures"]["offers"][0]["stay"] = json!(false);
    let why = text(refused_publication(&gone));
    assert!(why.contains("keep their place"), "{why}");
}
