//! M15 part B. A player moves a piece across a board the author drew, and what the
//! author's steps change on the board changes where the piece may go.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, lit, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;

fn two_seats(book: &Value) -> Project {
    published(book, Dice::Seed(1), &Value::Null, &Value::Null)
}

/// Three columns and two rows. A wall with one gate keeps the first column from
/// the second, and the ferry crosses it for a coin.
fn yard() -> Value {
    json!({
        "id": "yard", "name": "The yard",
        "layouts": [{"id": "floor", "step": {"move": 1},
            "shape": {"kind": "squares", "columns": 3, "rows": 2},
            "spots": [{"id": "3,1", "name": "the well", "price": {"move": 1}}]}],
        "edges": [
            {"id": "gate", "name": "the gate", "from": "floor/1,1", "to": "floor/2,1"},
            {"id": "ferry", "name": "the ferry", "from": "floor/1,2", "to": "floor/2,2",
                "price": {"coin": 1}},
        ],
        "pieces": [{"id": "pawn", "name": "Pawn", "start": ["floor/1,1", "floor/1,2"]}],
    })
}

fn go(more: Value) -> Value {
    let step = json!({"op": "board", "do": "move", "board": "yard", "piece": "pawn", "as": "went"});
    merged(step, more)
}

fn gate(how: &str) -> Value {
    json!({"op": "board", "do": "crossing", "board": "yard", "crossing": "gate", "open": how})
}

fn crossing(actions: Value, board: Value) -> Value {
    book(
        "crossing",
        actions,
        json!({
            "resources": [resource("coin", 2, 9, "personal", json!({})),
                resource("tally", 0, 99, "personal", json!({}))],
            "boards": [board],
        }),
    )
}

fn walk_and_gate() -> Value {
    crossing(
        json!([
            action("walk", json!([go(json!({"points": lit(2)}))]), json!({})),
            action("turn-gate", json!([gate("switch")]), json!({})),
        ]),
        yard(),
    )
}

fn stands(table: &Project, seat: &str) -> Value {
    let boards = table.view(seat)["boards"].clone();
    let pieces = boards[0]["pieces"].clone();
    let own = pieces.rows().iter().find(|row| row["owner"] == *seat);
    own.unwrap()["place"].clone()
}

#[test]
fn closing_one_crossing_changes_where_a_piece_can_stop() {
    let table = two_seats(&walk_and_gate());
    assert_eq!(stands(&table, "ada"), "A1");
    assert_eq!(stands(&table, "bo"), "A2");
    table.play("walk", "ada", json!({}));
    // Bo stands on A2, so Ada can go through it and not stop there.
    let open = json!([
        "B1 · 1 movement",
        "B2 by the gate · 2 movement",
        "B2 by the ferry · 1 movement and 1 Coin",
        "C2 · 2 movement and 1 Coin"
    ]);
    assert_eq!(keys(&table.answers("ada")), open);
    assert_eq!(table.answers("bo"), json!({}));
    table.reload();
    table.answer("B1 · 1 movement", "ada");
    assert_eq!(stands(&table, "ada"), "B1");
    assert_eq!(table.balance("coin", "ada"), 2);

    table.play("turn-gate", "bo", json!({}));
    table.play("walk", "bo", json!({}));
    let shut = table.answers("bo");
    assert!(!shut.to_string().contains("the gate"), "{shut}");
    table.proof();
}

#[test]
fn a_way_is_paid_for_once_and_a_stale_or_foreign_answer_changes_nothing() {
    let table = two_seats(&walk_and_gate());
    table.play("turn-gate", "ada", json!({}));
    table.play("walk", "bo", json!({}));
    let answers = table.answers("bo");
    let ferry = answers["B2 · 1 Coin"].s();
    table.refuse(ferry, "ada", json!({}));
    assert_eq!(
        table.blocked("walk", "ada"),
        "Waiting for the acting player"
    );
    table.answer("B2 · 1 Coin", "bo");
    assert_eq!(table.balance("coin", "bo"), 1);
    assert_eq!(stands(&table, "bo"), "B2");
    table.refuse(ferry, "bo", json!({}));
    assert_eq!(table.balance("coin", "bo"), 1);
    table.proof();
}

#[test]
fn an_action_with_nowhere_to_go_says_so() {
    let mut board = yard();
    board["pieces"][0]["blocks"] = json!("everything");
    let authored = crossing(
        json!([
            action("walk", json!([go(json!({"points": lit(5)}))]), json!({})),
            action("turn-gate", json!([gate("close")]), json!({})),
            // The same step later in an action goes on without a move.
            action(
                "try",
                json!([
                    adjust("tally", 1, json!({})),
                    go(json!({"points": lit(5)})),
                    branch(
                        ref_to("went"),
                        json!([]),
                        json!([adjust("tally", 10, json!({}))])
                    ),
                ]),
                json!({})
            ),
        ]),
        board,
    );
    let table = two_seats(&authored);
    table.play("turn-gate", "ada", json!({}));
    assert_eq!(table.blocked("walk", "ada"), "There is nowhere to go");
    table.refuse("walk", "ada", json!({}));
    table.play("try", "ada", json!({}));
    assert_eq!(table.balance("tally", "ada"), 11);
    table.proof();
}

#[test]
fn a_move_can_be_declined_and_later_steps_read_what_it_used() {
    let authored = crossing(
        json!([action(
            "walk",
            json!([
                go(
                    json!({"spaces": lit(2), "exact": true, "optional": true, "prompt": "Two spaces"})
                ),
                adjust("tally", ref_to("went.spent"), json!({})),
                adjust("tally", ref_to("went.spaces"), json!({})),
            ]),
            json!({})
        )]),
        yard(),
    );
    let table = two_seats(&authored);
    table.play("walk", "ada", json!({}));
    table.answer("Stay here", "ada");
    assert_eq!(table.balance("tally", "ada"), 0);
    table.play("walk", "ada", json!({}));
    // Two spaces to the well cost three, because the well itself costs one.
    table.answer("the well · 3 movement", "ada");
    assert_eq!(table.balance("tally", "ada"), 5);
    table.proof();
}

#[test]
fn a_player_with_several_pieces_says_which_one_moves() {
    let board = json!({
        "id": "yard", "layouts": [{"id": "ring", "step": {"move": 1},
            "shape": {"kind": "points", "lanes": [{"spots": ["dock", "mill", "inn"], "loops": true}]},
            "spots": [{"id": "dock", "name": "Dock"}, {"id": "mill", "name": "Mill"}, {"id": "inn", "name": "Inn"}]}],
        "pieces": [{"id": "pawn", "each": 2, "blocks": "nothing", "start": ["ring/dock", "ring/mill"]}],
    });
    let steps = json!([go(json!({"spaces": lit(1)}))]);
    let table = two_seats(&crossing(json!([action("sail", steps, json!({}))]), board));
    table.play("sail", "ada", json!({}));
    assert_eq!(
        keys(&table.answers("ada")),
        json!(["The one on Dock", "The one on Mill"])
    );
    table.answer("The one on Mill", "ada");
    table.reload();
    table.answer("Inn · 1 movement", "ada");
    let boards = table.view("bo")["boards"].clone();
    let own = boards[0]["pieces"]
        .rows()
        .iter()
        .filter(|row| row["owner"] == "ada");
    assert_eq!(list(own.map(|row| &row["place"])), json!(["Dock", "Inn"]));
    table.proof();
}

#[test]
fn a_board_that_cannot_be_played_is_refused_with_the_reason() {
    let refused = |change: fn(&mut Value)| {
        let mut authored = walk_and_gate();
        change(&mut authored["procedures"]);
        text(refused_publication(&authored))
    };
    for (change, why) in [
        (
            (|doc| doc["boards"][0]["edges"][0]["price"] = json!({"gold": 1})) as fn(&mut Value),
            "gold is neither",
        ),
        (
            |doc| doc["boards"][0]["edges"][0]["to"] = json!("floor/9,9"),
            "floor/9,9",
        ),
        (
            |doc| doc["boards"][0]["pieces"][0]["start"] = json!(["floor/9,9"]),
            "choose a place",
        ),
        (
            |doc| doc["procedures"][0]["steps"][0]["piece"] = json!("knight"),
            "choose which piece",
        ),
        (
            |doc| doc["procedures"][0]["steps"][0]["board"] = json!("sea"),
            "choose a board",
        ),
        (
            |doc| doc["procedures"][1]["steps"][0]["crossing"] = json!("door"),
            "choose a crossing",
        ),
        (
            |doc| doc["procedures"][0]["steps"][0]["points"] = json!({"lit": "far"}),
            "is a number",
        ),
    ] {
        let said = refused(change);
        assert!(said.contains(why), "{why}: {said}");
    }
}
