//! M15 part B. A player moves a piece across a board the author drew, and what the
//! author's steps change on the board changes where the piece may go.

use enedi_core::native_host::NativeHost;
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
                resource("tally", 0, 99, "personal", json!({"other_write": true}))],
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

fn happens(when: &str, more: Value, procedure: &str) -> Value {
    let row = json!({"id": format!("{when}-{procedure}"), "when": when, "procedure": procedure});
    merged(row, more)
}

/// The yard with both ways open, where moving sets rules off.
fn trapped(rows: Value, actions: Value) -> Value {
    let mut board = yard();
    board["layouts"][0]["spots"] = json!([{"id": "2,1", "tags": ["mud"]}]);
    board["edges"][0]["marks"] = json!(["toll"]);
    board["happens"] = rows;
    crossing(actions, board)
}

fn walk_far() -> Value {
    action("walk", json!([go(json!({"points": lit(2)}))]), json!({}))
}

fn tally(id: &str, by: i64) -> Value {
    action(id, json!([adjust("tally", by, json!({}))]), json!({}))
}

#[test]
fn a_piece_sets_off_rules_where_it_leaves_crosses_enters_and_stops() {
    let authored = trapped(
        json!([
            happens("leaves", json!({"at": "floor/1,1"}), "one"),
            happens("crosses", json!({"tag": "toll"}), "ten"),
            happens("enters", json!({"tag": "mud"}), "hundred"),
            happens("stops", json!({"piece": "pawn"}), "thousand"),
        ]),
        json!([
            walk_far(),
            tally("one", 1),
            tally("ten", 2),
            tally("hundred", 4),
            tally("thousand", 8)
        ]),
    );
    let table = two_seats(&authored);
    table.play("walk", "ada", json!({}));
    table.answer("C1 · 2 movement", "ada");
    assert_eq!(stands(&table, "ada"), "C1");
    assert_eq!(table.balance("tally", "ada"), 15);
    // Bo starts elsewhere and passes neither the gate nor the mud.
    table.play("walk", "bo", json!({}));
    table.answer("B2 · 1 Coin", "bo");
    assert_eq!(table.balance("tally", "bo"), 8);
    table.proof();
}

#[test]
fn a_rule_on_the_way_can_ask_and_can_end_the_move() {
    let ask = json!({"op": "choice", "as": "force", "prompt": "Force the gate shut?",
        "options": [{"id": "yes", "label": "Yes"}, {"id": "no", "label": "No"}]});
    let authored = trapped(
        json!([happens("leaves", json!({"at": "floor/1,1"}), "stop")]),
        json!([
            walk_far(),
            action("stop", json!([ask, gate("close")]), json!({}))
        ]),
    );
    let table = two_seats(&authored);
    table.play("walk", "ada", json!({}));
    table.answer("B1 by the gate · 1 movement", "ada");
    assert_eq!(stands(&table, "ada"), "A1");
    table.reload();
    table.answer("Yes", "ada");
    // The gate shut before the piece went through, so it stays and pays nothing.
    assert_eq!(stands(&table, "ada"), "A1");
    assert_eq!(table.answers("ada"), json!({}));
    table.proof();
}

#[test]
fn a_board_names_a_rule_that_is_missing() {
    let authored = trapped(
        json!([happens("crosses", json!({"at": "floor/1,1"}), "nothing")]),
        json!([walk_far()]),
    );
    let said = refused_publication(&authored).to_string();
    assert!(said.contains("choose the rule that runs"), "{said}");
    assert!(said.contains("choose a crossing of this board"), "{said}");
}

#[test]
fn a_step_that_turns_a_crossing_says_whether_it_is_open() {
    let turn = merged(gate("switch"), json!({"as": "gate"}));
    let then = branch(
        ref_to("gate"),
        json!([adjust("tally", 1, json!({}))]),
        json!([adjust("tally", 10, json!({}))]),
    );
    let rows = json!([action("turn-gate", json!([turn, then]), json!({}))]);
    let table = two_seats(&crossing(rows, yard()));
    table.play("turn-gate", "ada", json!({}));
    assert_eq!(table.balance("tally", "ada"), 10);
    table.play("turn-gate", "ada", json!({}));
    assert_eq!(table.balance("tally", "ada"), 11);
    table.proof();
}

#[test]
fn a_copied_layout_is_on_the_board_that_players_see() {
    let mut board = yard();
    board["copies"] = json!([{"id": "upstairs", "of": "floor"}]);
    let rows = json!([action("walk", json!([go(json!({}))]), json!({}))]);
    let table = two_seats(&crossing(rows, board));
    let shown = table.view("ada")["boards"][0]["layouts"].clone();
    let ids: Vec<&str> = shown.rows().iter().map(|row| row["id"].s()).collect();
    assert_eq!(ids, ["floor", "upstairs"]);
}

#[test]
fn a_copied_layout_has_crossings_of_its_own() {
    let mut board = yard();
    board["copies"] = json!([{"id": "upstairs", "of": "floor"}]);
    board["edges"][0]["marks"] = json!(["toll"]);
    board["edges"][0]["open"] = json!(false);
    board["pieces"][0]["start"] = json!(["upstairs/1,1", "upstairs/1,2"]);
    board["happens"] = json!([happens("crosses", json!({"tag": "toll"}), "pay")]);
    let mut lift = gate("open");
    lift["crossing"] = json!("upstairs.gate");
    let rows = json!([
        action("lift", json!([lift]), json!({})),
        action("walk", json!([go(json!({"spaces": lit(1)}))]), json!({})),
        tally("pay", 1),
    ]);
    let table = two_seats(&crossing(rows, board));
    let shut = || {
        let crossings = table.view("ada")["boards"][0]["crossings"].clone();
        let rows = crossings.rows().iter().filter(|row| row["open"] == false);
        rows.map(|row| row["id"].s().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(shut(), ["gate", "upstairs.gate"]);
    table.play("lift", "ada", json!({}));
    assert_eq!(shut(), ["gate"]);
    table.play("walk", "ada", json!({}));
    let to = keys(&table.answers("ada"));
    let to = to.rows().iter().find(|row| row.s().contains("B1"));
    table.answer(to.unwrap().s(), "ada");
    assert_eq!(table.balance("tally", "ada"), 1);
    table.proof();
}

fn does(what: &str, more: Value) -> Value {
    merged(
        json!({"op": "board", "do": what, "board": "yard", "as": "it"}),
        more,
    )
}

/// What the characters whose pieces the last step was about gain.
fn pay_owners(by: i64) -> Value {
    let whose = json!({"asked": "it", "gave": "theirs"});
    adjust("tally", by, json!({"target": whose}))
}

fn shared_tally(mut book: Value) -> Value {
    for row in book["procedures"]["resources"].as_array_mut().unwrap() {
        row["other_write"] = json!(true);
    }
    book
}

fn on_board(table: &Project, seat: &str) -> Vec<String> {
    let pieces = table.view(seat)["boards"][0]["pieces"].clone();
    let rows = pieces.rows().iter().filter(|row| !row["at"].is_null());
    rows.map(|row| {
        format!(
            "{} {} {}",
            row["owner"].s(),
            row["name"].s(),
            row["place"].s()
        )
    })
    .collect()
}

#[test]
fn a_worker_takes_a_slot_and_sends_home_whoever_stood_there() {
    let mut board = yard();
    board["layouts"][0]["spots"] = json!([{"id": "2,1", "name": "the mill", "tags": ["slot"]},
        {"id": "3,2", "name": "the inn", "tags": ["slot"]}]);
    board["pieces"] = json!([{"id": "hand", "name": "Worker", "each": 2, "blocks": "nothing"}]);
    board["happens"] = json!([happens("stops", json!({"tag": "slot"}), "send-home")]);
    let here = json!({"near": {"most": 0}});
    let authored = shared_tally(crossing(
        json!([
            action(
                "work",
                json!([does("put", json!({"piece": "hand", "to": {"tag": "slot"}}))]),
                json!({})
            ),
            action(
                "send-home",
                json!([
                    does(
                        "take",
                        json!({"whose": "others", "from": here, "all": true})
                    ),
                    pay_owners(3)
                ]),
                json!({})
            ),
        ]),
        board,
    ));
    let table = two_seats(&authored);
    table.play("work", "ada", json!({}));
    assert_eq!(keys(&table.answers("ada")), json!(["the mill", "the inn"]));
    table.answer("the mill", "ada");
    table.play("work", "bo", json!({}));
    table.reload();
    table.answer("the mill", "bo");
    assert_eq!(on_board(&table, "ada"), ["bo Worker the mill"]);
    assert_eq!(table.balance("tally", "ada"), 3);
    assert_eq!(table.balance("tally", "bo"), 0);
    // The second hand goes on the same slot, and then there is none left.
    table.play("work", "bo", json!({}));
    table.answer("the mill", "bo");
    assert_eq!(table.blocked("work", "bo"), "There is no piece for this");
    table.proof();
}

#[test]
fn a_piece_that_moves_onto_another_captures_it_and_is_promoted() {
    let mut board = yard();
    board["pieces"] = json!([
        {"id": "man", "name": "Man", "start": ["floor/1,1", "floor/3,1"], "blocks": "passing"},
        {"id": "king", "name": "King", "each": 1}]);
    board["happens"] = json!([happens("stops", json!({"piece": "man"}), "capture")]);
    let here = json!({"near": {"most": 0}});
    let mut go = go(json!({}));
    go["piece"] = json!("man");
    let authored = crossing(
        json!([
            action("walk", json!([go]), json!({})),
            action(
                "capture",
                json!([
                    does(
                        "take",
                        json!({"piece": "man", "whose": "others", "from": here})
                    ),
                    branch(
                        ref_to("it"),
                        json!([does(
                            "become",
                            json!({"piece": "man", "into": "king", "from": {"at": "floor/3,1"}})
                        )]),
                        json!([])
                    ),
                ]),
                json!({})
            ),
        ]),
        board,
    );
    let table = two_seats(&authored);
    table.play("walk", "ada", json!({}));
    let to = keys(&table.answers("ada"));
    let to = to.rows().iter().find(|row| row.s().starts_with("the well"));
    assert!(to.is_some(), "{}", table.answers("ada"));
    table.answer(to.unwrap().s(), "ada");
    assert_eq!(on_board(&table, "bo"), ["ada King the well"]);
    table.proof();
}

#[test]
fn only_the_piece_on_top_of_a_pile_can_go() {
    let mut board = yard();
    board["pieces"] = json!([{"id": "stone", "name": "Stone", "each": 1, "stacks": true,
        "blocks": "nothing", "start": ["floor/1,1"]}]);
    let authored = crossing(
        json!([action(
            "lift",
            json!([does("take", json!({"piece": "stone"}))]),
            json!({})
        )]),
        board,
    );
    let table = two_seats(&authored);
    assert_eq!(table.blocked("lift", "ada"), "There is no piece for this");
    table.play("lift", "bo", json!({}));
    table.play("lift", "ada", json!({}));
    assert!(on_board(&table, "ada").is_empty());
    table.proof();
}

#[test]
fn a_shot_needs_range_and_a_clear_line() {
    let mut board = yard();
    board["edges"] = json!([]);
    board["pieces"] = json!([{"id": "pawn", "name": "Pawn",
        "start": ["floor/1,1", "floor/3,1"]},
        {"id": "crate", "name": "Crate", "owner": "table", "blocks_sight": true,
            "start": ["floor/2,1"]}]);
    let aim = |most: Value| json!({"near": {"of": "pawn", "least": 1, "most": most, "sees": true}});
    let seen = json!({"pieces": {"board": "yard", "piece": "pawn", "whose": "others",
        "where": aim(json!(2))}});
    let any = json!({"calc": "gt", "of": [seen, lit(0)]});
    let authored = crossing(
        json!([
            action(
                "shoot",
                json!([does(
                    "take",
                    json!({"piece": "pawn", "whose": "others", "from": aim(lit(2))})
                )]),
                json!({"available": any})
            ),
            action(
                "clear",
                json!([does("take", json!({"piece": "crate", "whose": "table"}))]),
                json!({})
            ),
        ]),
        board,
    );
    let table = two_seats(&authored);
    assert_ne!(table.blocked("shoot", "ada"), "");
    table.play("clear", "ada", json!({}));
    assert_eq!(table.blocked("shoot", "ada"), "");
    table.play("shoot", "ada", json!({}));
    assert_eq!(on_board(&table, "bo"), ["ada Pawn A1"]);
    table.proof();
}

#[test]
fn a_push_sends_a_piece_away_until_something_is_in_the_way() {
    let mut board = yard();
    board["edges"] = json!([]);
    board["pieces"][0]["start"] = json!(["floor/1,1", "floor/2,1"]);
    board["happens"] = json!([happens("enters", json!({"at": "floor/3,1"}), "splash")]);
    let beside = json!({"near": {"of": "pawn", "least": 1, "most": 2}});
    let push = does(
        "push",
        json!({"piece": "pawn", "whose": "others", "from": beside, "spaces": lit(3)}),
    );
    let hurt = branch(
        ref_to("it.hit"),
        json!([adjust("tally", 1, json!({}))]),
        json!([]),
    );
    let authored = crossing(
        json!([
            action("shove", json!([push, hurt]), json!({})),
            tally("splash", 5)
        ]),
        board,
    );
    let table = two_seats(&authored);
    table.play("shove", "ada", json!({}));
    // Away from A1 there are two ways round, and both end on C2.
    assert_eq!(on_board(&table, "bo"), ["ada Pawn A1", "bo Pawn C2"]);
    assert_eq!(table.balance("tally", "ada"), 1, "it ran into the edge");
    assert_eq!(
        table.blocked("shove", "bo"),
        "There is no piece for this",
        "too far away"
    );
    table.proof();
}

#[test]
fn a_piece_jumps_over_another_and_takes_it() {
    let mut board = yard();
    board["edges"] = json!([]);
    board["pieces"][0]["start"] = json!(["floor/1,1", "floor/2,1"]);
    let jump = does(
        "jump",
        json!({"piece": "pawn", "over": "others", "capture": true}),
    );
    let authored = shared_tally(crossing(
        json!([action("jump", json!([jump, pay_owners(2)]), json!({}))]),
        board,
    ));
    let table = two_seats(&authored);
    assert_eq!(table.blocked("jump", "bo"), "There is nowhere for it to go");
    table.play("jump", "ada", json!({}));
    assert_eq!(on_board(&table, "bo"), ["ada Pawn the well"]);
    assert_eq!(table.balance("tally", "bo"), 2);
    table.proof();
}

#[test]
fn a_move_says_it_was_made_and_a_shared_piece_is_nobodys_own() {
    let score = |by: i64| json!([adjust("tally", by, json!({}))]);
    let own = json!({"pieces": {"board": "yard"}});
    let mut board = yard();
    let crate_ = json!({"id": "crate", "owner": "table", "start": ["floor/3,2"]});
    board["pieces"].as_array_mut().unwrap().push(crate_);
    let walk = json!([
        go(json!({"points": lit(2)})),
        branch(ref_to("went"), score(3), score(9))
    ]);
    let count = json!([{"op": "adjust", "resource": "tally", "amount": own}]);
    let book = crossing(
        json!([
            action("walk", walk, json!({})),
            action("count", count, json!({}))
        ]),
        board,
    );
    let table = two_seats(&book);
    table.play("count", "ada", json!({}));
    assert_eq!(table.balance("tally", "ada"), 1);
    table.play("walk", "ada", json!({}));
    table.answer("B1 \u{b7} 1 movement", "ada");
    assert_eq!(table.balance("tally", "ada"), 4);
}

fn put(more: Value) -> Value {
    let step = json!({"op": "board", "do": "put", "board": "map", "piece": "token", "as": "put"});
    merged(step, more)
}

fn pieces(more: Value) -> Value {
    json!({"pieces": merged(json!({"board": "map", "whose": "own"}), more)})
}

/// Four by three squares, three regions of four, and plenty of tokens each.
fn lands() -> Value {
    let column = |n: u32| json!([format!("f/{n},1"), format!("f/{n},2"), format!("f/{n},3")]);
    json!({
        "id": "map", "name": "The lands",
        "layouts": [{"id": "f", "shape": {"kind": "squares", "columns": 4, "rows": 3}}],
        "regions": [
            {"id": "west", "name": "The west", "worth": 2, "places": column(1)},
            {"id": "middle", "worth": 3, "places": column(2)},
            {"id": "east", "worth": 5, "places": column(4)},
        ],
        "pieces": [{"id": "token", "name": "Token", "each": 12, "blocks": "nothing"}],
    })
}

/// Everyone counts what their own pieces make.
fn measure(what: Value) -> Value {
    let set = json!({"op": "adjust", "resource": "tally", "amount": pieces(what)});
    action("measure", json!([set]), json!({}))
}

fn placed(table: &Project, seat: &str, places: &[&str]) {
    for place in places {
        table.play("place", seat, json!({}));
        table.answer(place, seat);
    }
}

#[test]
fn most_pieces_in_a_region_scores_it_and_a_tie_scores_nobody() {
    let score = json!([
        {"op": "gather", "from": "regions.map", "as": "areas"},
        {"op": "repeat", "over": ref_to("areas"), "as": "area", "max": 20, "steps": [
            {"op": "gather", "from": "everyone", "as": "first", "order": "highest",
                "by": pieces(json!({"whose": "each", "where": {"region": ref_to("area")}})),
                "where": {"calc": "gt", "of": [
                    pieces(json!({"whose": "each", "where": {"region": ref_to("area")}})), lit(0)]},
                "take": lit(1), "ties": "none"},
            adjust("tally", 1, json!({"target": {"picked": "first"}})),
        ]},
    ]);
    let book = crossing(
        json!([
            action("place", json!([put(json!({}))]), json!({})),
            action("score", score, json!({}))
        ]),
        lands(),
    );
    let table = two_seats(&book);
    placed(&table, "ada", &["A1", "A2", "B1"]);
    placed(&table, "bo", &["A3", "B2", "D1"]);
    table.play("score", "ada", json!({}));
    // Ada holds the west, the middle is a tie, and Bo holds the east.
    assert_eq!(table.balance("tally", "ada"), 1);
    assert_eq!(table.balance("tally", "bo"), 1);
}

#[test]
fn a_rule_reads_what_pieces_make_together() {
    for (what, ada) in [
        (json!({"measure": "line"}), 3),
        (json!({"measure": "line", "slant": true}), 3),
        (json!({"measure": "group"}), 4),
        (json!({"measure": "groups"}), 2),
        (json!({"measure": "places"}), 5),
        (json!({"measure": "regions"}), 3),
        (json!({"measure": "full"}), 2),
        (
            json!({"measure": "joins", "first": {"region": "west"}, "second": {"region": "middle"}}),
            1,
        ),
        (
            json!({"measure": "joins", "first": {"region": "west"}, "second": {"region": "east"}}),
            0,
        ),
    ] {
        let book = crossing(
            json!([
                action("place", json!([put(json!({}))]), json!({})),
                measure(what.clone())
            ]),
            lands(),
        );
        let table = two_seats(&book);
        placed(&table, "ada", &["A1", "A2", "A3", "B3", "D1"]);
        placed(&table, "bo", &["C1"]);
        table.play("measure", "ada", json!({}));
        assert_eq!(table.balance("tally", "ada"), ada, "{what}");
    }
}

#[test]
fn pieces_shut_in_what_they_surround() {
    let mut board = lands();
    board["layouts"][0]["shape"]["rows"] = json!(3);
    let book = crossing(
        json!([
            action("place", json!([put(json!({}))]), json!({})),
            measure(json!({"measure": "enclosed"}))
        ]),
        board,
    );
    let table = two_seats(&book);
    placed(&table, "ada", &["B1", "A2", "B3"]);
    table.play("measure", "ada", json!({}));
    assert_eq!(table.balance("tally", "ada"), 0);
    placed(&table, "ada", &["C2"]);
    table.play("measure", "ada", json!({}));
    assert_eq!(table.balance("tally", "ada"), 1);
}

/// Each player marks a sheet of their own. A number may stand once in a row, and
/// goes only where the sheet asks for what was rolled.
#[test]
fn every_player_marks_a_sheet_of_their_own() {
    let mut sheet = lands();
    sheet["each"] = json!(true);
    sheet["layouts"][0]["spots"] = json!([
        {"id": "1,1", "tags": ["6"]}, {"id": "2,1", "tags": ["6"]}, {"id": "3,2", "tags": ["6"]},
        {"id": "4,3", "tags": ["5"]},
    ]);
    let mark = put(json!({"to": {"tag": ref_to("resource.coin"), "empty": true,
        "alone": {"within": "row"}}}));
    let mut book = crossing(
        json!([
            action("mark", json!([mark]), json!({})),
            measure(json!({"measure": "pieces"}))
        ]),
        sheet,
    );
    book["procedures"]["resources"][0]["initial"] = json!(6);
    let table = two_seats(&book);
    table.play("mark", "ada", json!({}));
    let open = |seat: &str| -> Vec<String> {
        let answers = table.answers(seat);
        answers.as_object().unwrap().keys().cloned().collect()
    };
    assert_eq!(open("ada"), ["A1", "B1", "C2"]);
    let on = table.state()["pause"]["board"].clone();
    assert_eq!(on, "map@ada");
    table.answer("A1", "ada");
    // The other six of that row is gone for Ada, and still open to Bo.
    table.play("mark", "bo", json!({}));
    assert_eq!(open("bo"), ["A1", "B1", "C2"]);
    table.answer("B1", "bo");
    let boards = table.view("bo")["boards"].clone();
    let named: Vec<&str> = boards.rows().iter().map(|row| row["name"].s()).collect();
    assert_eq!(named, ["Ada: The lands", "Bo: The lands"]);
    table.play("mark", "ada", json!({}));
    table.play("measure", "ada", json!({}));
    assert_eq!(table.balance("tally", "ada"), 2);
    table.play("measure", "bo", json!({}));
    assert_eq!(table.balance("tally", "bo"), 1);
    table.refuse("mark", "ada", json!({}));
}

#[test]
fn a_count_that_cannot_work_is_named() {
    for (what, text) in [
        (json!({"whose": "each"}), "looks at each player"),
        (json!({"measure": "charm"}), "choose what to count"),
        (json!({"measure": "joins"}), "two places"),
        (json!({"where": {"region": "sky"}}), "region"),
    ] {
        let book = crossing(json!([measure(what.clone())]), lands());
        let refused = refused_publication(&book).to_string();
        assert!(refused.contains(text), "{what}: {refused}");
    }
}

/// Roads run off the sides of square tiles. A hall lies there from the start,
/// with Ada's and Bo's pawns on it.
fn streets(sides: &str) -> Value {
    let port = |side: u8| json!({"cell": {"across": 0, "down": 0}, "side": side, "kind": "road", "spot": "road"});
    let tile = |id: &str, name: &str, ports: Value| {
        json!({"id": id, "name": name, "grid": "squares", "cells": [{"across": 0, "down": 0}],
            "spots": [{"id": "road", "name": "Road", "tags": ["road"]}], "ports": ports})
    };
    json!({
        "id": "map", "name": "The streets",
        "layouts": [{"id": "land", "step": {"move": 1}, "shape": {"kind": "tiles", "columns": 3,
            "rows": 3, "grid": "squares", "sides": sides}}],
        "tiles": [tile("hall", "The hall", json!([port(1)])),
            tile("bend", "Bend", json!([port(0), port(1)])),
            tile("end", "Dead end", json!([port(0)]))],
        "laid": [{"id": "start", "tile": "hall", "layout": "land", "column": 2, "row": 2}],
        "pieces": [{"id": "pawn", "name": "Pawn", "start": ["land/start.road"],
            "blocks": "nothing"}],
    })
}

fn tile(does: &str, more: Value) -> Value {
    let step = json!({"op": "board", "do": does, "board": "map", "as": "laid"});
    merged(step, more)
}

fn open_to(table: &Project, seat: &str) -> Vec<String> {
    let answers = table.answers(seat);
    let mut open: Vec<String> = answers.as_object().unwrap().keys().cloned().collect();
    open.sort();
    open
}

#[test]
fn a_tile_is_laid_where_its_sides_match_and_the_way_goes_on() {
    let walk = json!({"op": "board", "do": "move", "board": "map", "piece": "pawn",
        "points": lit(1), "as": "went"});
    let paid = json!({"op": "adjust", "resource": "tally", "amount": ref_to("laid.touching")});
    let book = crossing(
        json!([
            action(
                "lay",
                json!([tile("lay", json!({"tile": "bend", "beside": {}})), paid]),
                json!({})
            ),
            action("walk", json!([walk]), json!({})),
            action(
                "lift",
                json!([
                    tile("lift", json!({"tile": "bend"})),
                    adjust(
                        "tally",
                        5,
                        json!({"target": {"asked": "laid", "gave": "theirs"}})
                    )
                ]),
                json!({})
            ),
        ]),
        streets("match"),
    );
    let table = two_seats(&book);
    let blocked = |name: &str, seat: &str| {
        let actions = table.view(seat)["actions"].clone();
        let row = actions.rows().iter().find(|row| row["id"] == name).cloned();
        row.unwrap()["blocked"].clone()
    };
    assert_eq!(blocked("walk", "ada"), "There is nowhere to go");
    assert_eq!(blocked("lift", "ada"), "There is no tile for this");
    table.play("lay", "ada", json!({}));
    // East of the hall its road goes on. Elsewhere the hall has a plain side.
    assert_eq!(open_to(&table, "ada"), ["A2", "B1", "B3", "C2"]);
    table.answer("C2", "ada");
    assert_eq!(
        open_to(&table, "ada"),
        ["Turned a quarter to the left", "Turned half round"]
    );
    table.answer("Turned half round", "ada");
    assert_eq!(table.balance("tally", "ada"), 1);
    table.play("walk", "ada", json!({}));
    table.answer("Road on Bend 1 \u{b7} 1 movement", "ada");
    assert_eq!(stands(&table, "ada"), "Road on Bend 1");
    // A tile takes what stands on it away, and the rule knows whose it was.
    table.play("lift", "bo", json!({}));
    assert_eq!(table.balance("tally", "ada"), 6);
    assert_eq!(stands(&table, "ada"), "off the board");
    table.proof();
}

#[test]
fn a_tile_turns_and_moves_with_the_pieces_on_it() {
    let on = json!({"from": {"near": {"of": "pawn", "most": 0}}});
    let book = crossing(
        json!([
            action(
                "turn",
                json!([tile("turn", merged(on.clone(), json!({"spaces": lit(1)})))]),
                json!({})
            ),
            action("choose", json!([tile("turn", on.clone())]), json!({})),
            action(
                "shift",
                json!([tile("shift", merged(on, json!({"spaces": lit(1)})))]),
                json!({})
            ),
        ]),
        streets("any"),
    );
    let table = two_seats(&book);
    let hall = |key: &str| table.view("ada")["boards"][0]["tiles"][0][key].clone();
    assert_eq!(hall("turn"), 0);
    table.play("turn", "ada", json!({}));
    assert_eq!(hall("turn"), 1);
    assert_eq!(hall("ports")[0]["side"], 2);
    table.play("choose", "ada", json!({}));
    table.answer("Turned a quarter to the left", "ada");
    assert_eq!(hall("turn"), 0);
    table.play("shift", "ada", json!({}));
    assert_eq!(open_to(&table, "ada"), ["A2", "B1", "B3", "C2"]);
    table.answer("B1", "ada");
    assert_eq!(hall("cells"), json!([[2, 1]]));
    for seat in ["ada", "bo"] {
        assert_eq!(stands(&table, seat), "Road on The hall");
    }
}

#[test]
fn a_tile_that_lies_face_down_shows_nothing_until_it_is_turned_up() {
    let score = json!({"op": "adjust", "resource": "tally",
        "amount": pieces(json!({"piece": "pawn", "where": {"tile": "last"}}))});
    let bring = put(json!({"piece": "pawn", "from": {"tag": "road"}, "to": {"tile": "last"}}));
    let book = crossing(
        json!([
            action(
                "hide",
                json!([tile(
                    "lay",
                    json!({"tile": "end", "hidden": true, "beside": {}})
                )]),
                json!({})
            ),
            action(
                "reveal",
                json!([
                    tile(
                        "reveal",
                        json!({"beside": {"near": {"of": "pawn", "most": 0}}})
                    ),
                    bring,
                    score
                ]),
                json!({})
            ),
        ]),
        streets("match"),
    );
    let table = two_seats(&book);
    table.refuse("reveal", "ada", json!({}));
    table.play("hide", "ada", json!({}));
    table.answer("C2", "ada");
    let seen = table.view("bo").to_string();
    assert!(
        !seen.contains("Dead end") && !seen.contains("\"end\""),
        "{seen}"
    );
    table.play("reveal", "ada", json!({}));
    let shown = table.view("bo")["boards"][0]["tiles"][1].clone();
    // Its one road has to meet the road of the hall.
    assert_eq!(shown["turn"], 3, "{shown}");
    assert_eq!(stands(&table, "ada"), "Road on Dead end 1");
    assert_eq!(table.balance("tally", "ada"), 1);
    table.proof();
}

#[test]
fn a_drawn_card_says_which_tile_is_laid() {
    let mut book = crossing(
        json!([action(
            "explore",
            json!([
                {"op": "draw", "from": "stack", "to": "shown"},
                tile("lay", json!({"tile": ref_to("zone.shown"), "beside": {}}))
            ]),
            json!({})
        )]),
        streets("match"),
    );
    book["procedures"]["cards"] = json!([{"id": "end", "label": "Dead end"}]);
    book["procedures"]["zones"] = json!([
        {"id": "stack", "owner": "shared", "visibility": "gm", "initial": ["end"]},
        {"id": "shown", "owner": "shared", "visibility": "public"}]);
    let table = two_seats(&book);
    table.play("explore", "ada", json!({}));
    assert_eq!(table.view("ada")["boards"][0]["tiles"][1], Value::Null);
    table.answer("C2", "ada");
    let name = table.view("ada")["boards"][0]["tiles"][1]["name"].clone();
    assert_eq!(name, "Dead end");
}

/// Five squares by five. Ada's tank looks right from A3, and Bo's looks left.
fn field() -> Value {
    json!({
        "id": "field", "layouts": [{"id": "f", "step": {"move": 1},
            "shape": {"kind": "squares", "columns": 5, "rows": 5},
            "spots": [{"id": "3,3", "cover": 1, "tags": ["wood"]}, {"id": "4,4", "opaque": true}]}],
        "pieces": [{"id": "tank", "name": "Tank", "faces": true, "facing": 1,
            "start": ["f/1,3", "f/5,3"]}],
        "edges": [{"id": "wall", "from": "f/4,3", "to": "f/5,3", "cover": 2}],
    })
}

fn on_field(what: &str, more: Value) -> Value {
    let step = json!({"op": "board", "do": what, "board": "field", "as": "did"});
    merged(step, more)
}

fn seen_from(arc: &str, most: i64) -> Value {
    json!({"near": {"of": "tank", "least": 1, "most": most, "arc": arc}})
}

fn facing(table: &Project, seat: &str) -> Value {
    let boards = table.view(seat)["boards"].clone();
    let pieces = boards[0]["pieces"].clone();
    let own = pieces.rows().iter().find(|row| row["owner"] == *seat);
    own.unwrap()["facing"].clone()
}

#[test]
fn a_piece_aims_only_where_it_faces_and_cover_counts() {
    let aim = on_field(
        "aim",
        json!({"whose": "others", "from": seen_from("front", 6)}),
    );
    let authored = crossing(
        json!([
            action(
                "shoot",
                json!([
                    aim,
                    adjust("tally", ref_to("did.cover"), json!({})),
                    adjust("tally", ref_to("did.spaces"), json!({})),
                    adjust(
                        "tally",
                        10,
                        json!({"target": {"asked": "did", "gave": "theirs"}})
                    ),
                ]),
                json!({})
            ),
            action(
                "turn",
                json!([on_field("face", json!({"piece": "tank"}))]),
                json!({})
            ),
            action(
                "turn-left",
                json!([on_field(
                    "face",
                    json!({"piece": "tank", "spaces": lit(-1)})
                )]),
                json!({})
            ),
            action(
                "ambush",
                json!([on_field(
                    "aim",
                    json!({"whose": "others", "from":
                        {"near": {"of": "tank", "least": 1, "most": 9, "flank": "back"}}})
                )]),
                json!({})
            ),
        ]),
        field(),
    );
    let table = two_seats(&authored);
    table.play("shoot", "ada", json!({}));
    // Four places away, behind a wall that is worth more than the wood.
    assert_eq!(table.balance("tally", "ada"), 6);
    assert_eq!(table.balance("tally", "bo"), 10);
    // Bo looks away from Ada, off the board, and is open to her from the back.
    assert_eq!(table.blocked("shoot", "bo"), "There is no piece for this");
    table.play("ambush", "ada", json!({}));
    assert_eq!(table.blocked("ambush", "bo"), "There is no piece for this");
    table.play("turn", "bo", json!({}));
    assert_eq!(
        keys(&table.answers("bo")),
        json!(["Up", "Down", "To the left"])
    );
    table.reload();
    table.answer("To the left", "bo");
    assert_eq!(facing(&table, "bo"), 3);
    table.play("turn-left", "ada", json!({}));
    assert_eq!(facing(&table, "ada"), 0);
    table.refuse("shoot", "ada", json!({}));
    table.proof();
}

#[test]
fn a_blast_and_a_cone_hit_everyone_in_them() {
    let to = json!({"to": {"near": {"of": "tank", "most": 3, "least": 1}}});
    let blast = merged(
        json!({"area": "burst", "spaces": lit(1), "whose": "anyone"}),
        to,
    );
    let cone = json!({"area": "cone", "spaces": lit(4), "whose": "others", "sees": true,
        "to": seen_from("front", 1)});
    let paid = json!({"target": {"asked": "did", "gave": "theirs"}});
    let gone = json!({"op": "board", "do": "take", "board": "field", "whose": "anyone",
        "all": true, "from": {"area": "last"}});
    let authored = shared_tally(crossing(
        json!([
            action(
                "blast",
                json!([on_field("sweep", blast), adjust("tally", 1, paid.clone())]),
                json!({})
            ),
            action(
                "breathe",
                json!([on_field("sweep", cone), adjust("tally", 10, paid), gone]),
                json!({})
            ),
        ]),
        field(),
    ));
    let table = two_seats(&authored);
    table.play("blast", "ada", json!({}));
    let asked = keys(&table.answers("ada")).to_string();
    assert!(asked.contains("D3 · hits 1 piece"), "{asked}");
    assert!(asked.contains("C3 · hits nothing"), "{asked}");
    assert!(
        !asked.contains("E3"),
        "it is four places away, so out of reach: {asked}"
    );
    table.answer("D3 · hits 1 piece", "ada");
    assert_eq!(table.balance("tally", "bo"), 1);
    // The cone goes out the way she looks, so there is nothing to ask.
    table.play("breathe", "ada", json!({}));
    assert_eq!(table.balance("tally", "bo"), 11);
    let boards = table.view("bo")["boards"].clone();
    let gone = boards[0]["pieces"]
        .rows()
        .iter()
        .filter(|row| row["at"].is_null());
    assert_eq!(gone.count(), 1, "{boards}");
    table.proof();
}

/// What stands on a board can score, and can bring the game to its end.
#[test]
fn a_score_counts_the_pieces_on_a_board() {
    let mut board = field();
    board["pieces"][0]["each"] = json!(2);
    board["pieces"][0]["start"] = json!(["f/1,3", "f/5,3", "f/1,1", "f/5,5"]);
    let all = |whose: &str| json!({"pieces": {"board": "field", "piece": "tank", "whose": whose}});
    let lose = on_field("take", json!({"piece": "tank", "all": true}));
    let mut authored = crossing(json!([action("lose", json!([lose]), json!({}))]), board);
    authored["procedures"]["scoring"] = json!({
        "lines": [{"id": "tanks", "label": "Tanks", "count": all("own"), "worth": 3}],
        "endings": [{"id": "routed", "label": "A side is routed",
            "needs": [{"count": all("own"), "is": "at_most", "than": 0}]}],
    });
    let table = two_seats(&authored);
    let totals = || -> Vec<Value> {
        let score = table.view("ada")["score"]["rows"].clone();
        score
            .rows()
            .iter()
            .map(|row| row["total"].clone())
            .collect()
    };
    assert_eq!(totals(), [6, 6]);
    table.play("lose", "ada", json!({}));
    let score = table.view("bo")["score"].clone();
    assert_eq!(score["over"], true, "{score}");
    assert_eq!(by_id(&score["rows"], "ada")["total"], 0);
    assert_eq!(by_id(&score["rows"], "bo")["won"], true);
}

/// Two of a player's pieces can send a line through the same first place from two
/// sides. Both lines are offered, and each says where it starts.
#[test]
fn two_lines_through_one_place_are_two_choices() {
    let mut board = field();
    board["pieces"] = json!([{"id": "tank", "name": "Tank", "each": 2,
        "start": ["f/1,3", "f/2,4", "f/5,5", "f/4,5"]}]);
    let line = json!({"area": "line", "spaces": lit(2), "whose": "anyone",
        "to": {"near": {"of": "tank", "least": 1, "most": 1}}});
    let steps = json!([on_field("sweep", line)]);
    let table = two_seats(&crossing(json!([action("fire", steps, json!({}))]), board));
    table.play("fire", "ada", json!({}));
    let asked = keys(&table.answers("ada")).to_string();
    for way in ["B3 from A3 · hits nothing", "B3 from B4 · hits nothing"] {
        assert!(asked.contains(way), "{way}: {asked}");
    }
    table.reload();
    table.answer("B3 from B4 · hits nothing", "ada");
    table.proof();
}

#[test]
fn a_piece_drives_a_set_way_until_something_stops_it() {
    let drive = |parts: Value| on_field("drive", json!({"piece": "tank", "way": parts}));
    let hit = branch(
        ref_to("did.hit"),
        json!([adjust("tally", 1, json!({}))]),
        json!([]),
    );
    let authored = crossing(
        json!([
            action(
                "curve",
                json!([drive(json!(["ahead", "ahead", "left", "ahead"])), hit]),
                json!({})
            ),
            action(
                "far",
                json!([
                    drive(json!(["ahead", "ahead", "ahead", "right"])),
                    branch(
                        ref_to("did.hit"),
                        json!([adjust("tally", 1, json!({}))]),
                        json!([])
                    )
                ]),
                json!({})
            ),
            action(
                "walk",
                json!([on_field("move", json!({"piece": "tank", "spaces": lit(1)}))]),
                json!({})
            ),
        ]),
        field(),
    );
    let table = two_seats(&authored);
    table.play("curve", "ada", json!({}));
    assert_eq!(stands(&table, "ada"), "C2");
    assert_eq!(facing(&table, "ada"), 0);
    assert_eq!(table.balance("tally", "ada"), 0);
    // One place on is the edge, and there it stays, still looking up.
    table.play("far", "ada", json!({}));
    assert_eq!(stands(&table, "ada"), "C1");
    assert_eq!(facing(&table, "ada"), 0);
    assert_eq!(table.balance("tally", "ada"), 1);
    // A piece that walks looks the way it went.
    table.play("walk", "ada", json!({}));
    table.answer("B1 · 1 movement", "ada");
    assert_eq!(facing(&table, "ada"), 3);
    table.proof();
}

/// Everything that a seat's desk is sent, as one text.
fn sent(table: &Project, seat: &str) -> String {
    text(table.engine.ask(seat, "/api/state"))
}

/// Four squares in a row. Ada's spy hides, and Bo's guard walks.
fn alley() -> Value {
    json!({
        "id": "alley", "layouts": [{"id": "a", "step": {"move": 1},
            "shape": {"kind": "squares", "columns": 4, "rows": 2}}],
        "pieces": [
            {"id": "spy", "name": "Spy", "hidden": true, "blocks": "everything", "start": ["a/1,1", ""]},
            {"id": "guard", "name": "Guard", "blocks": "nothing", "start": ["a/1,2", "a/4,1"]}],
    })
}

fn in_alley(what: &str, more: Value) -> Value {
    let step = json!({"op": "board", "do": what, "board": "alley", "as": "did"});
    merged(step, more)
}

fn hunt() -> Value {
    let mut board = alley();
    // Bo's own spy begins off the board.
    board["pieces"][0]["start"] = json!(["a/1,1", "a/4,2"]);
    let sneak = in_alley("move", json!({"piece": "spy", "spaces": lit(1)}));
    let walk = in_alley("move", json!({"piece": "guard", "spaces": lit(2)}));
    let look = |more: Value| {
        in_alley(
            "seek",
            merged(json!({"piece": "spy", "whose": "others"}), more),
        )
    };
    let found = |by: i64| {
        branch(
            ref_to("did"),
            json!([adjust("tally", by, json!({}))]),
            json!([]),
        )
    };
    crossing(
        json!([
            action("sneak", json!([sneak]), json!({})),
            action("walk", json!([walk]), json!({})),
            action(
                "surface",
                json!([in_alley("show", json!({"piece": "spy", "spaces": lit(1)}))]),
                json!({})
            ),
            action("look", json!([look(json!({})), found(1)]), json!({})),
            action(
                "track",
                json!([look(json!({"trail": true})), found(10)]),
                json!({})
            ),
            action(
                "count",
                json!([adjust(
                    "tally",
                    json!({"pieces": {"board": "alley", "whose": "others", "piece": "spy"}}),
                    json!({})
                )]),
                json!({"available": {"calc": "gt", "of": [
                    {"pieces": {"board": "alley", "whose": "others", "piece": "spy"}}, lit(0)]}})
            ),
        ]),
        board,
    )
}

#[test]
fn a_hidden_piece_leaves_no_sign_wherever_it_goes() {
    let (one, other) = (two_seats(&hunt()), two_seats(&hunt()));
    for (table, to) in [(&one, "B1 · 1 movement"), (&other, "A2 · 1 movement")] {
        table.play("sneak", "ada", json!({}));
        // While Ada decides, Bo learns no more than that she does.
        assert!(
            !sent(table, "bo").contains("a/2,1\""),
            "{}",
            sent(table, "bo")
        );
        table.answer(to, "ada");
    }
    assert_ne!(one.view("ada")["boards"], other.view("ada")["boards"]);
    assert_eq!(one.view("bo"), other.view("bo"));
    assert_eq!(sent(&one, "bo"), sent(&other, "bo"));
    assert!(!text(one.view("bo")["boards"].clone()).contains("spy:ada"));
    // Counting what he can't see is not open to him, and looking always is.
    assert_ne!(one.blocked("count", "bo"), "");
    for table in [&one, &other] {
        table.play("look", "bo", json!({}));
        assert_eq!(table.answers("bo").as_object().unwrap().len(), 8);
    }
    one.answer("B1", "bo");
    other.answer("B1", "bo");
    assert_eq!(one.balance("tally", "bo"), 1);
    assert_eq!(other.balance("tally", "bo"), 0);
    let seen = one.view("bo")["boards"][0]["last_seen"].clone();
    assert_eq!(seen[0]["place"], "B1", "{seen}");
    one.proof();
    other.proof();
}

/// What the table's own address answers a player who sends it one action, and
/// the same one again.
pub fn answered(table: &Project, seat: &str, action: &str) -> [Value; 2] {
    let folder = Folder::new();
    let path = folder.path().join("table.sqlite");
    let campaign = table.engine.campaign();
    let host = NativeHost::open(path.to_str().unwrap(), "answered", campaign).unwrap();
    host.request(json!({"op": "tokens", "host_token": "host", "guest_token": "guest"}))
        .unwrap();
    let joined = host
        .client_request(
            json!({"op": "join", "connection_id": "phone", "token": "guest",
            "seat": seat, "claim_id": "claim"}),
        )
        .unwrap();
    let send = json!({"op": "submit", "connection_id": "phone",
        "connection_token": joined["connection_token"],
        "command": {"type": "play", "schema": 1, "id": "sent", "procedure": action,
            "actor": seat, "inputs": {}}});
    let said = [(); 2].map(|()| {
        let mut said = host.client_request(send.clone()).unwrap();
        assert_eq!(said["ok"], true, "{said}");
        said.as_object_mut().unwrap().remove("connection_token");
        said
    });
    drop(host);
    said
}

/// The table answers a player who talks to it without a screen, too.
#[test]
fn the_answer_to_an_action_tells_nothing_of_a_hidden_piece() {
    let (one, other) = (two_seats(&hunt()), two_seats(&hunt()));
    for (table, to) in [(&one, "B1 · 1 movement"), (&other, "A2 · 1 movement")] {
        table.play("sneak", "ada", json!({}));
        table.answer(to, "ada");
    }
    for action in ["surface", "look"] {
        let told = [&one, &other].map(|table| answered(table, "bo", action));
        for said in told.iter().flatten() {
            assert!(said["result"].is_object(), "{said}");
            assert!(!said.to_string().contains("spy:ada"), "{said}");
        }
        assert_eq!(told[0], told[1], "{action}");
    }
}

#[test]
fn a_hidden_piece_is_shown_where_it_was_and_goes_on_unseen() {
    let table = two_seats(&hunt());
    for to in ["B1 · 1 movement", "C1 · 1 movement"] {
        table.play("sneak", "ada", json!({}));
        table.answer(to, "ada");
    }
    table.play("surface", "ada", json!({}));
    let seen = || table.view("bo")["boards"][0]["last_seen"][0].clone();
    assert_eq!(seen()["place"], "C1");
    assert_eq!(seen()["way"], json!(["B1"]));
    table.play("sneak", "ada", json!({}));
    table.answer("C2 · 1 movement", "ada");
    table.reload();
    assert_eq!(seen()["place"], "C1", "only where it was shown");
    // The guard may try to go through C2, and stops where something stands.
    table.play("walk", "bo", json!({}));
    let ways = keys(&table.answers("bo")).to_string();
    assert!(ways.contains("C2"), "{ways}");
    let way = table.answers("bo");
    let way = way
        .as_object()
        .unwrap()
        .keys()
        .find(|way| way.starts_with("C2"));
    table.answer(way.unwrap(), "bo");
    let own = |place: &str| on_board(&table, "bo").contains(&format!("bo Guard {place}"));
    assert!(own("C1") || own("D2"), "{:?}", on_board(&table, "bo"));
    // A track tells that it was there, and not where it is now.
    table.play("track", "bo", json!({}));
    table.answer("A1", "bo");
    assert_eq!(table.balance("tally", "bo"), 10);
    assert_eq!(seen()["place"], "C1");
    table.proof();
}

#[test]
fn every_seat_sees_what_its_own_pieces_see_and_remembers_the_rest() {
    let mut board = alley();
    board["sight"] = json!({"range": 1, "ground": true});
    board["layouts"][0]["shape"]["rows"] = json!(1);
    board["layouts"][0]["spots"] = json!([{"id": "3,1", "name": "the vault"}]);
    board["pieces"] = json!([{"id": "guard", "name": "Guard", "blocks": "nothing",
        "start": ["a/1,1", "a/4,1"]}]);
    let walk = in_alley("move", json!({"piece": "guard", "spaces": lit(3)}));
    let authored = crossing(json!([action("walk", json!([walk]), json!({}))]), board);
    let table = two_seats(&authored);
    let board = |seat: &str| table.view(seat)["boards"][0].clone();
    assert_eq!(board("ada")["unknown"], json!(["a/3,1", "a/4,1"]));
    assert!(!sent(&table, "ada").contains("the vault"));
    assert_eq!(on_board(&table, "ada"), ["ada Guard A1"]);
    table.play("walk", "ada", json!({}));
    // Three places are in reach, and she knows of one.
    assert_eq!(keys(&table.answers("ada")), json!(["B1 · 1 movement"]));
    assert!(
        !sent(&table, "bo").contains("B1 ·"),
        "{}",
        sent(&table, "bo")
    );
    table.answer("B1 · 1 movement", "ada");
    assert!(sent(&table, "ada").contains("the vault"));
    table.play("walk", "ada", json!({}));
    table.answer("the vault · 1 movement", "ada");
    // Now they see each other.
    assert_eq!(on_board(&table, "bo").len(), 2);
    table.play("walk", "ada", json!({}));
    table.answer("A1 · 2 movement", "ada");
    assert_eq!(on_board(&table, "bo"), ["bo Guard D1"]);
    assert_eq!(board("bo")["last_seen"][0]["place"], "the vault");
    assert_eq!(board("ada")["last_seen"][0]["place"], "D1");
    assert_eq!(board("ada")["unseen"], json!(["a/3,1", "a/4,1"]));
    // Bo looks there, and it is gone.
    table.play("walk", "bo", json!({}));
    table.answer("the vault · 1 movement", "bo");
    assert_eq!(board("bo")["last_seen"], json!([]));
    table.proof();
}

#[test]
fn a_secret_sheet_stays_with_its_player() {
    let board = json!({
        "id": "alley", "each": true, "secret": true,
        "layouts": [{"id": "a", "shape": {"kind": "squares", "columns": 3, "rows": 1}}],
        "pieces": [{"id": "mark", "name": "Mark", "each": 3}],
    });
    let mark = in_alley("put", json!({"piece": "mark"}));
    let authored = crossing(json!([action("mark", json!([mark]), json!({}))]), board);
    let (one, other) = (two_seats(&authored), two_seats(&authored));
    for (table, to) in [(&one, "A1"), (&other, "C1")] {
        table.play("mark", "ada", json!({}));
        table.answer(to, "ada");
    }
    assert_eq!(one.view("bo")["boards"].rows().len(), 1);
    assert_eq!(sent(&one, "bo"), sent(&other, "bo"));
    assert_ne!(one.view("ada")["boards"], other.view("ada")["boards"]);
    one.proof();
}

/// Roads between towns: a-b, b-c, c-d and d-b make a loop on a stalk, and
/// another road leads from b to e.
fn roads() -> Value {
    let town = |id: &str| json!({"id": id, "name": id.to_uppercase(), "tags": ["town"]});
    let road = |id: &str| json!({"id": id, "name": format!("Road {id}")});
    let mut links = Vec::new();
    for road in ["ab", "bc", "cd", "db", "be"] {
        for end in road.split("").filter(|end| !end.is_empty()) {
            links.push(json!({"id": format!("{road}-{end}"),
                "from": format!("m/{road}"), "to": format!("m/{end}")}));
        }
    }
    json!({
        "id": "map", "name": "The roads", "links": links,
        "layouts": [{"id": "m", "shape": {"kind": "points"}, "spots": [
            town("a"), town("b"), town("c"), town("d"), town("e"),
            road("ab"), road("bc"), road("cd"), road("db"), road("be")]}],
        "pieces": [{"id": "token", "name": "Token", "each": 12, "blocks": "everything"}],
    })
}

#[test]
fn the_longest_route_passes_towns_and_uses_no_road_twice() {
    let route = json!({"measure": "route", "through": {"tag": "town"}});
    let book = crossing(
        json!([
            action("place", json!([put(json!({}))]), json!({})),
            measure(route.clone())
        ]),
        roads(),
    );
    let ends = |ada: &[&str], bo: &[&str]| {
        let table = two_seats(&book);
        placed(&table, "ada", ada);
        placed(&table, "bo", bo);
        table.play("measure", "ada", json!({}));
        table.balance("tally", "ada")
    };
    // Three roads that meet in one town are a route of two.
    assert_eq!(ends(&["Road ab", "Road bc", "Road be"], &[]), 2);
    // Round the loop, and out of it by the town it began in.
    let all = ["Road ab", "Road bc", "Road cd", "Road db", "Road be"];
    assert_eq!(ends(&all, &[]), 5);
    // Somebody else's piece in the town breaks it there.
    assert_eq!(ends(&all, &["B"]), 3);
    // Without the towns no road follows another.
    let plain = crossing(
        json!([
            action("place", json!([put(json!({}))]), json!({})),
            measure(json!({"measure": "route"}))
        ]),
        roads(),
    );
    let table = two_seats(&plain);
    placed(&table, "ada", &["Road ab", "Road bc"]);
    table.play("measure", "ada", json!({}));
    assert_eq!(table.balance("tally", "ada"), 1);
}
