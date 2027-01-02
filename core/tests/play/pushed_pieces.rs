//! M20. A test of skill on the screen: a player pushes a piece along a board. Where
//! it stops is worked out by the table, the same for every way of answering.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, lit, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;

fn seated(book: &Value, seed: u32) -> Project {
    let seats = ["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(seed), &json!(seats), &Value::Null)
}

fn board(more: Value) -> Value {
    merged(
        json!({"id": "lane", "label": "Lane", "width": 200, "length": 600, "size": 20,
            "slide": 600, "zones": [
                {"id": "eye", "label": "the eye", "points": 5, "ring": 40, "across": 100, "from": 400},
                {"id": "far", "label": "the far end", "points": 2, "from": 300, "to": 600}]}),
        more,
    )
}

/// Push a piece and score it, count one's own pieces, or sweep the board.
fn lane(surface: Value, push: Value) -> Value {
    let on = |does: &str, more: Value| {
        merged(json!({"op": "launch", "surface": "lane", "do": does}), more)
    };
    let push = merged(
        on("push", json!({"as": "landed", "prompt": "Push a piece"})),
        push,
    );
    let add = |name: &str| json!({"op": "adjust", "resource": "points", "amount": ref_to(name)});
    book(
        "lanes",
        json!([
            action("push", json!([push, add("landed")]), json!({})),
            action(
                "count",
                json!([
                    on("count", json!({"as": "mine", "whose": "own"})),
                    add("mine")
                ]),
                json!({})
            ),
            action(
                "sweep",
                json!([on("clear", json!({})), adjust("points", 0, json!({}))]),
                json!({})
            ),
        ]),
        json!({"resources": [resource("points", 0, 99, "personal", json!({}))],
            "surfaces": [surface]}),
    )
}

/// The open push of this seat.
fn open(table: &Project, seat: &str) -> Value {
    let rows = table.view(seat)["actions"].clone();
    let row = rows.rows().iter().find(|row| row["launch"].is_object());
    row.cloned().unwrap_or(Value::Null)
}

fn at(from: i64, at: i64, strength: i64) -> Value {
    json!({"picked": {"from": from, "at": at, "strength": strength}})
}

fn push(table: &Project, seat: &str, answer: Value) {
    table.play("push", seat, json!({}));
    let id = open(table, seat)["id"].clone();
    table.play(id.s(), seat, answer);
}

fn points(table: &Project, seat: &str) -> i64 {
    table.balance("points", seat).as_i64().unwrap()
}

#[test]
fn a_piece_scores_where_it_stops_and_stays_for_the_others() {
    let table = seated(&lane(board(json!({})), json!({})), 1);
    table.play("push", "ada", json!({}));
    let asked = open(&table, "ada");
    assert_eq!(asked["label"], "Push a piece");
    let id = asked["id"].s().to_string();
    // Only her, only a push that the board allows, and nothing changes otherwise.
    assert!(open(&table, "bo").is_null());
    for (n, (seat, bad)) in [
        ("bo", at(100, 100, 66)),
        ("ada", at(2, 100, 66)),
        ("ada", at(100, 900, 66)),
        ("ada", at(100, 100, 0)),
        ("ada", json!({})),
        ("ada", json!({"picked": {"from": "x"}})),
    ]
    .into_iter()
    .enumerate()
    {
        let bad = merged(bad, json!({"command_id": format!("bad-{n}")}));
        table.refuse(&id, seat, bad);
        assert_eq!(table.state()["boards"], Value::Null);
    }
    table.reload();
    table.play(&id, "ada", at(100, 100, 66));
    assert_eq!(points(&table, "ada"), 5);
    table.refuse(
        &id,
        "ada",
        json!({"command_id": "again", "picked": at(50, 50, 50)["picked"]}),
    );
    // Everybody sees the same board, in words too, and hears what happened.
    for seat in ["ada", "bo", "cy"] {
        let shown = table.view(seat)["boards"][0].clone();
        let piece = &shown["pieces"][0];
        assert_eq!(
            (&piece["who"], &piece["points"]),
            (&json!("Ada"), &json!(5))
        );
        assert_eq!(piece["zone"], "the eye", "{shown}");
    }
    let heard = text(table.engine.ask("cy", "/api/state")["transcript"].clone());
    assert!(
        heard.contains("Ada pushes a piece to the eye: 5 points."),
        "{heard}"
    );
    // Bo knocks it out of the eye, and a count goes by what lies there now.
    push(&table, "bo", at(100, 100, 100));
    table.play("count", "ada", json!({}));
    let shown = table.view("ada")["boards"][0]["pieces"].clone();
    let hers = shown.rows().iter().find(|row| row["by"] == "ada");
    let left = hers.map_or(0, |row| row["points"].as_i64().unwrap());
    assert!(left < 5, "{shown}");
    assert_eq!(points(&table, "ada"), 5 + left);
    table.proof();
    table.play("sweep", "cy", json!({}));
    assert!(table.view("ada")["boards"].is_null());
    table.proof();
}

#[test]
fn the_same_push_goes_as_far_on_every_table_and_less_far_on_a_rough_one() {
    let stops = |slide: i64, wobble: i64, seed: u32| {
        let table = seated(
            &lane(board(json!({"slide": slide})), json!({"wobble": wobble})),
            seed,
        );
        push(&table, "ada", at(60, 120, 80));
        table.proof();
        table.reload();
        table.state()["boards"]["lane"]["pieces"][0].clone()
    };
    let steady = stops(600, 0, 1);
    assert_eq!(steady, stops(600, 0, 9));
    assert!(stops(300, 0, 1)["y"].as_i64() < steady["y"].as_i64());
    // What goes astray comes from the table's own dice, never from the answer.
    let stray = stops(600, 20, 1);
    assert_eq!(stray, stops(600, 20, 1));
    assert!((2..9).any(|seed| stops(600, 20, seed) != stray));
}

#[test]
fn a_full_near_edge_refuses_the_next_push_before_it_asks() {
    let small = board(json!({"width": 40, "length": 100, "slide": 100,
        "zones": [{"id": "all", "label": "the board", "points": 1}]}));
    let table = seated(&lane(small.clone(), json!({})), 1);
    push(&table, "ada", at(20, 20, 1));
    assert_eq!(
        table.refuse("push", "bo", json!({})),
        "There is no room to start a piece"
    );
    assert_eq!(table.state()["boards"]["lane"]["pieces"].rows().len(), 1);
    // The author can let the action go on instead.
    let table = seated(&lane(small.clone(), json!({"none": "skip"})), 1);
    push(&table, "ada", at(20, 20, 1));
    table.play("push", "bo", json!({}));
    assert_eq!(points(&table, "bo"), 0);
    // A line that a piece has to pass takes a weak push off again.
    let table = seated(&lane(merged(small, json!({"short": 30})), json!({})), 1);
    push(&table, "ada", at(20, 20, 1));
    assert_eq!(points(&table, "ada"), 0);
    table.play("push", "bo", json!({}));
    table.proof();
}

#[test]
fn a_board_that_cannot_be_played_is_not_published() {
    let why = |surface: Value, push: Value| text(refused_publication(&lane(surface, push)));
    assert!(why(board(json!({"size": 190})), json!({})).contains("at most half"));
    assert!(why(board(json!({"zones": []})), json!({})).contains("place that scores"));
    assert!(why(board(json!({})), json!({"surface": "other"})).contains("board that this book has"));
    assert!(why(board(json!({})), json!({"wobble": lit(3)})).contains("from 0 to 50"));
}

#[test]
fn a_question_without_a_control_on_any_page_is_not_published() {
    let paged = |zones: Value| {
        let mut book = lane(board(json!({})), json!({}));
        book["layout"] = json!({"player": zones, "gm": {"scene": ["advance"]}});
        book
    };
    let hidden = paged(json!({"play": ["scene"], "off": ["authored_actions"]}));
    let refused = enedi_core::document::compile_bundle(&hidden);
    let why = serde_json::to_string(&refused["diagnostics"]).unwrap();
    assert!(why.contains("Push a piece"), "{why}");
    assert!(
        why.contains("no page of the players can answer it"),
        "{why}"
    );
    let table = seated(&paged(json!({"play": ["authored_actions"]})), 1);
    push(&table, "ada", at(100, 100, 66));
    assert_eq!(points(&table, "ada"), 5);
}
