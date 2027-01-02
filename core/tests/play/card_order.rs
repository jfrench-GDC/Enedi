//! M13. Cards that are looked at, kept, put back in an order, dealt round the table
//! and turned over without a shuffle.

use serde_json::{json, Value};

use crate::projects::{action, book, published, refused_publication, Project};
use crate::table::*;

const LETTERS: [&str; 9] = [
    "ash", "birch", "cedar", "dogwood", "elm", "fir", "gum", "hazel", "iron",
];

fn three_seats(book: &Value) -> Project {
    let seats = ["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn send(cards: Value, from: &str, to: &str, more: Value) -> Value {
    merged(
        json!({"op": "send", "cards": cards, "from": from, "to": to}),
        more,
    )
}

fn pick(name: &str, from: &str, more: Value) -> Value {
    merged(
        json!({"op": "select", "as": name, "prompt": format!("Pick {name}"),
            "from": format!("zone.{from}")}),
        more,
    )
}

fn first(count: i64) -> Value {
    json!({"first": {"lit": count}})
}

/// A stock of nine cards, a hand, somewhere private to look, and a waste pile.
fn woods(procedures: Value) -> Value {
    let cards: Vec<Value> = (LETTERS.iter())
        .map(|id| json!({"id": id, "label": capital(id)}))
        .collect();
    book(
        "woods",
        procedures,
        json!({"cards": cards, "zones": [
            {"id": "stock", "owner": "shared", "visibility": "gm", "initial": LETTERS},
            {"id": "hand", "owner": "personal", "visibility": "owner"},
            {"id": "eyes", "owner": "personal", "visibility": "owner"},
            {"id": "waste", "owner": "shared", "visibility": "public"},
        ]}),
    )
}

fn question(table: &Project, seat: &str) -> String {
    let view = table.view(seat);
    let mut rows = view["actions"].rows().iter();
    let row = rows.find(|row| row["pick"].is_object());
    row.unwrap_or_else(|| panic!("{seat} is not asked"))["id"]
        .s()
        .to_string()
}

fn picked(names: &[&str]) -> Value {
    json!({"picked": names.iter().map(|id| json!({"id": id})).collect::<Vec<_>>()})
}

#[test]
fn a_player_looks_at_three_keeps_one_and_puts_two_back_in_order() {
    let one = json!({"least": {"lit": 0}, "most": {"lit": 1}});
    let both = json!({"least": {"lit": 2}, "ordered": true, "none": "skip"});
    let look = json!([
        send(first(3), "stock", "eyes", json!({})),
        pick("kept", "eyes", one),
        send(json!({"picked": "kept"}), "eyes", "hand", json!({})),
        pick("back", "eyes", both),
        send(
            json!({"picked": "back"}),
            "eyes",
            "stock",
            json!({"at": "next"})
        ),
    ]);
    let table = three_seats(&woods(json!([action("look", look, json!({}))])));
    table.play("look", "ada", json!({}));
    table.reload();
    let eyes = by_id(&table.view("ada")["zones"], "eyes").clone();
    assert_eq!(eyes["cards"][1]["label"], "Birch", "{eyes}");
    for other in ["bo", "cy"] {
        let seen = text(table.engine.ask(other, "/api/state"));
        assert!(!seen.contains("irch"), "{other}: {seen}");
    }
    table.refuse(&question(&table, "ada"), "bo", picked(&["birch"]));
    table.play(&question(&table, "ada"), "ada", picked(&["birch"]));
    table.reload();
    let ask = question(&table, "ada");
    table.refuse(&ask, "ada", picked(&["cedar"]));
    table.play(&ask, "ada", picked(&["cedar", "ash"]));
    assert_eq!(table.zone("hand", "ada"), json!(["birch"]));
    assert_eq!(table.zone("eyes", "ada"), json!([]));
    let stock = table.state()["zones"]["stock"].clone();
    assert_eq!(
        list(stock.rows()[..3].iter()),
        json!(["cedar", "ash", "dogwood"])
    );
    // Keeping nothing is allowed, and then all three go back.
    table.play("look", "bo", json!({}));
    table.play(&question(&table, "bo"), "bo", picked(&[]));
    table.play(
        &question(&table, "bo"),
        "bo",
        picked(&["dogwood", "ash", "cedar"]),
    );
    assert_eq!(table.state()["zones"]["stock"][0], "dogwood");
    table.proof();
}

/// Three cards go to the waste, and the waste becomes the stock again.
fn turning(turned: bool) -> Value {
    let all = json!({"all": true});
    woods(json!([
        action(
            "bury",
            json!([send(all.clone(), "stock", "hand", json!({}))]),
            json!({})
        ),
        action(
            "drop",
            json!([
                pick("one", "hand", json!({"most": {"lit": 1}})),
                send(json!({"picked": "one"}), "hand", "waste", json!({}))
            ]),
            json!({})
        ),
        action(
            "turn",
            json!([send(all, "waste", "stock", json!({"turned": turned}))]),
            json!({})
        ),
        action(
            "take",
            json!([{"op": "draw", "from": "stock", "to": "eyes", "count": 1}]),
            json!({})
        ),
    ]))
}

#[test]
fn a_pile_turned_over_without_a_shuffle_keeps_its_order() {
    for (turned, next) in [(false, "ash"), (true, "cedar")] {
        let table = three_seats(&turning(turned));
        table.play("bury", "ada", json!({}));
        for card in ["ash", "birch", "cedar"] {
            table.play("drop", "ada", json!({}));
            table.play(&question(&table, "ada"), "ada", picked(&[card]));
        }
        table.play("turn", "ada", json!({}));
        table.reload();
        table.play("take", "ada", json!({}));
        assert_eq!(table.zone("eyes", "ada"), json!([next]));
        table.proof();
    }
}

#[test]
fn everyone_is_dealt_to_and_a_hand_is_changed_once() {
    let deal = json!([send(first(2), "stock", "hand", json!({"seat": "everyone"}))]);
    let again = json!([
        send(json!({"all": true}), "hand", "stock", json!({})),
        {"op": "shuffle", "zone": "stock", "into": "stock"},
        send(first(1), "stock", "hand", json!({})),
    ]);
    let gift = json!([
        pick("gift", "hand", json!({"most": {"lit": 1}})),
        send(
            json!({"picked": "gift"}),
            "hand",
            "hand",
            json!({"seat": "next"})
        )
    ]);
    let table = three_seats(&woods(json!([
        action("deal", deal, json!({})),
        action("again", again, json!({})),
        action("give", gift, json!({})),
    ])));
    table.play("deal", "bo", json!({}));
    assert_eq!(table.zone("hand", "bo"), json!(["ash", "birch"]));
    assert_eq!(table.zone("hand", "ada"), json!(["elm", "fir"]));
    // Whoever deals learns no more than anyone else.
    let seen = text(table.engine.ask("bo", "/api/state"));
    assert!(seen.contains("ash"), "{seen}");
    for card in ["cedar", "edar", "elm", "Elm", "fir\"", "Fir"] {
        assert!(!seen.contains(card), "{card}: {seen}");
    }
    table.play("give", "bo", json!({}));
    table.play(&question(&table, "bo"), "bo", picked(&["ash"]));
    assert_eq!(table.zone("hand", "cy"), json!(["cedar", "dogwood", "ash"]));
    table.play("again", "ada", json!({}));
    assert_eq!(table.zone("hand", "ada").rows().len(), 1);
    let all: usize = ["ada", "bo", "cy"]
        .iter()
        .map(|seat| table.zone("hand", seat).rows().len())
        .sum();
    assert_eq!(all + table.state()["zones"]["stock"].rows().len(), 9);
    table.proof();
}

#[test]
fn a_card_goes_beside_another_in_a_hand_kept_in_order() {
    let beside = json!({"op": "choice", "as": "by", "prompt": "Before which?", "type": "card",
        "options": [{"id": "any", "each": "zone.hand"}]});
    let table = three_seats(&woods(json!([
        action(
            "deal",
            json!([send(first(3), "stock", "hand", json!({}))]),
            json!({})
        ),
        action(
            "slip",
            json!([
                beside,
                send(
                    first(1),
                    "stock",
                    "hand",
                    json!({"at": "before", "beside": {"ref": "by"}})
                )
            ]),
            json!({})
        ),
        action(
            "flip",
            json!([send(
                json!({"all": true}),
                "hand",
                "hand",
                json!({"turned": true})
            )]),
            json!({})
        ),
    ])));
    table.play("deal", "ada", json!({}));
    table.play("slip", "ada", json!({}));
    table.reload();
    table.answer("Cedar", "ada");
    assert_eq!(
        table.zone("hand", "ada"),
        json!(["ash", "birch", "dogwood", "cedar"])
    );
    table.play("flip", "ada", json!({}));
    assert_eq!(
        table.zone("hand", "ada"),
        json!(["cedar", "dogwood", "birch", "ash"])
    );
    table.proof();
}

#[test]
fn a_step_that_cannot_send_cards_is_not_published() {
    for (step, why) in [
        (send(json!({}), "stock", "hand", json!({})), "which cards"),
        (
            send(first(1), "attic", "hand", json!({})),
            "a pile this book has",
        ),
        (
            send(first(1), "stock", "waste", json!({"seat": "next"})),
            "another player's",
        ),
        (
            send(json!({"picked": "x"}), "stock", "hand", json!({})),
            "earlier step picked",
        ),
        (
            send(first(1), "stock", "hand", json!({"at": "before"})),
            "put them beside",
        ),
    ] {
        let authored = woods(json!([action("go", json!([step]), json!({}))]));
        let said = text(refused_publication(&authored));
        assert!(said.contains(why), "{why}: {said}");
    }
}

#[test]
fn a_picked_card_goes_to_a_picked_player() {
    let give = json!([
        pick("gift", "hand", json!({"most": {"lit": 1}})),
        {"op": "select", "as": "friend", "prompt": "To whom?", "from": "others",
            "most": {"lit": 2}},
        send(json!({"picked": "gift"}), "hand", "hand", json!({"seat": {"picked": "friend"}})),
    ]);
    let deal = json!([send(first(2), "stock", "hand", json!({}))]);
    let table = three_seats(&woods(json!([
        action("deal", deal, json!({})),
        action("give", give, json!({})),
    ])));
    table.play("deal", "ada", json!({}));
    table.play("give", "ada", json!({}));
    table.play(&question(&table, "ada"), "ada", picked(&["birch"]));
    // One card cannot go to two players.
    let both = merged(picked(&["bo", "cy"]), json!({"command_id": "both"}));
    let said = table.refuse(&question(&table, "ada"), "ada", both);
    assert!(said.contains("one player only"), "{said}");
    table.play(&question(&table, "ada"), "ada", picked(&["cy"]));
    assert_eq!(table.zone("hand", "cy"), json!(["birch"]));
    assert_eq!(table.zone("hand", "ada"), json!(["ash"]));
    table.proof();
}
