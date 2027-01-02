//! M13. Cards that lie in columns and move between them with the cards on top.

use serde_json::{json, Value};

use crate::projects::{action, book, published, Project};
use crate::table::*;

fn one_seat(book: &Value) -> Project {
    let seats = json!([{"id": "ada", "name": "Ada", "hp": 9}, {"id": "bo", "name": "Bo", "hp": 9}]);
    published(book, Dice::Seed(1), &seats, &Value::Null)
}

fn moving() -> Value {
    json!([
        {"op": "choice", "as": "card", "type": "card", "prompt": "Move which card?",
            "options": [{"id": "any", "each": "lift.any"}]},
        {"op": "choice", "as": "where", "type": "entity", "prompt": "Where to?",
            "options": [{"id": "any", "each": "onto.card"}]},
        {"op": "shift", "card": {"ref": "card"}, "to": {"ref": "where"}},
    ])
}

/// A deal of one and then two cards, a stock to turn up two at a time, and a place
/// for each suit to be built up.
fn patience(stock: Value, more: Value) -> Value {
    let suits = [("tin", "pale"), ("oak", "dark")];
    let cards: Vec<Value> = (suits.iter())
        .flat_map(|(suit, shade)| {
            (1..=4).map(move |rank| {
                json!({"id": format!("{suit}-{rank}"), "label": format!("{} {rank}", capital(suit)),
                    "icons": {*suit: 1, *shade: 1, "size": rank}})
            })
        })
        .collect();
    let send = |from: &str, to: &str, count: i64, down: bool| {
        let mut step = json!({"op": "send", "cards": {"first": {"lit": count}},
            "from": from, "to": to});
        if down {
            step["down"] = json!(true);
        }
        step
    };
    let deal = json!([
        send("stock", "left", 1, false),
        send("stock", "right", 1, true),
        send("stock", "right", 1, false),
    ]);
    let recycle = json!([{"op": "send", "cards": {"all": true}, "from": "waste", "to": "stock"}]);
    let pile = |id: &str| json!({"id": id, "owner": "shared", "visibility": "public"});
    let mut row = json!({"id": "columns", "label": "Columns", "piles": ["left", "right"],
        "rank": "size", "suits": ["pale", "dark"], "suit": "differ", "lift": "run",
        "first": 4, "uncover": true});
    for (key, value) in more.as_object().into_iter().flatten() {
        row[key] = value.clone();
    }
    book(
        "patience",
        json!([
            action("deal", deal, json!({})),
            action("turn", json!([send("stock", "waste", 2, false)]), json!({})),
            action("recycle", recycle, json!({})),
            action("move", moving(), json!({})),
        ]),
        json!({"cards": cards, "zones": [
            {"id": "stock", "owner": "shared", "visibility": "gm", "initial": stock},
            pile("waste"), pile("left"), pile("right"), pile("built"),
        ], "groups": [{"id": "pair", "like": "run", "rank": "size", "least": 2, "most": 2}],
        "columns": [
            row,
            {"id": "waste", "piles": ["waste"], "closed": true},
            {"id": "built", "piles": ["built"], "rank": "size", "up": true,
                "suits": ["tin", "oak"], "suit": "one", "first": 1, "fixed": true},
        ]}),
    )
}

fn pile(table: &Project, id: &str) -> Value {
    table.state()["zones"][id].clone()
}

/// What the open question offers, by name.
fn offered(table: &Project) -> Value {
    let view = table.view("ada");
    let rows = view["actions"].rows().iter();
    let labels = rows.filter(|row| row["enabled"] != false);
    list(labels.map(|row| &row["label"]))
}

fn shift(table: &Project, card: &str, to: &str) {
    table.play("move", "ada", json!({}));
    table.answer(card, "ada");
    table.answer(to, "ada");
}

#[test]
fn a_run_moves_and_the_card_under_it_turns_up() {
    let stock = json!(["oak-4", "tin-1", "tin-3", "tin-2", "oak-2", "oak-1", "oak-3", "tin-4"]);
    let table = one_seat(&patience(stock, json!({})));
    table.play("deal", "ada", json!({}));
    assert_eq!(
        pile(&table, "right")[0],
        json!({"id": "tin-1", "down": true})
    );
    for seat in ["ada", "bo"] {
        let seen = text(table.engine.ask(seat, "/api/state"));
        assert!(!seen.contains("tin-1") && !seen.contains("Tin 1"), "{seen}");
        let right = by_id(&table.view(seat)["zones"], "right").clone();
        assert_eq!(right["count"], 2, "{right}");
        assert_eq!(right["cards"][0]["label"], "Face down", "{right}");
    }
    table.play("move", "ada", json!({}));
    table.reload();
    // Only the three can go anywhere, and only to the four of the other shade.
    assert!(
        !text(offered(&table)).contains("Oak 4"),
        "{}",
        offered(&table)
    );
    table.answer("Tin 3", "ada");
    assert!(
        !text(offered(&table)).contains("built"),
        "{}",
        offered(&table)
    );
    table.reload();
    table.answer("left", "ada");
    assert_eq!(pile(&table, "left"), json!(["oak-4", "tin-3"]));
    assert_eq!(pile(&table, "right"), json!(["tin-1"]), "it turned up");
    shift(&table, "Tin 1", "built");

    // Two at a time, and only the last of them is free to go.
    table.play("turn", "ada", json!({}));
    assert_eq!(pile(&table, "waste"), json!(["tin-2", "oak-2"]));
    shift(&table, "Oak 2", "left");
    shift(&table, "Tin 2", "built");
    assert_eq!(pile(&table, "built"), json!(["tin-1", "tin-2"]));
    // Three cards go together, and only a four can start an empty column.
    shift(&table, "Oak 4", "right");
    assert_eq!(pile(&table, "right"), json!(["oak-4", "tin-3", "oak-2"]));
    table.play("turn", "ada", json!({}));
    table.play("turn", "ada", json!({}));
    assert_eq!(pile(&table, "waste"), json!(["oak-1", "oak-3", "tin-4"]));
    shift(&table, "Tin 4", "left");
    shift(&table, "Oak 3", "left");
    table.play("recycle", "ada", json!({}));
    assert_eq!(pile(&table, "stock"), json!(["oak-1"]));
    table.proof();
}

/// A column whose uncovered cards already carry marks from play.
fn worn(left: Value) -> Value {
    let pile = |id: &str, cards: Value| json!({"id": id, "owner": "shared", "visibility": "public", "initial": cards});
    book(
        "worn-column",
        json!([action("move", moving(), json!({}))]),
        json!({
            "cards": [
                {"id": "oak-4", "label": "Oak 4"},
                {"id": "tin-3", "label": "Tin 3"},
                {"id": "pair", "label": "Pair"},
            ],
            "zones": [pile("left", left), pile("right", json!([]))],
            "columns": [{"id": "columns", "piles": ["left", "right"], "lift": "one",
                "uncover": true}],
            "in_play": [{"id": "play", "piles": ["left", "right"]}],
        }),
    )
}

fn worn_card(down: bool) -> Value {
    let mut card = json!({"id": "oak-4", "exhausted": true, "n": 2, "owner": "ada",
        "with": [{"id": "pair"}]});
    if down {
        card["down"] = json!(true);
    }
    card
}

#[test]
fn uncovering_a_column_keeps_what_play_wrote_on_the_card() {
    for down in [false, true] {
        let table = one_seat(&worn(json!([worn_card(down), "tin-3"])));
        shift(&table, "Tin 3", "right");
        assert_eq!(
            pile(&table, "left"),
            json!([worn_card(false)]),
            "down={down}"
        );
        assert_eq!(pile(&table, "right"), json!(["tin-3"]));
        table.reload();
        assert_eq!(pile(&table, "left"), json!([worn_card(false)]));
        table.proof();
    }
}

#[test]
fn a_whole_run_leaves_the_table() {
    let stock = json!(["oak-4", "tin-1", "tin-3"]);
    let table = one_seat(&patience(stock, json!({"whole": "pair", "to": "waste"})));
    table.play("deal", "ada", json!({}));
    shift(&table, "Tin 3", "left");
    assert_eq!(pile(&table, "left"), json!([]));
    assert_eq!(pile(&table, "waste"), json!(["oak-4", "tin-3"]));
    assert_eq!(pile(&table, "right"), json!(["tin-1"]));
    table.proof();
}
