//! Saltglass Parlour, the shipped example of answers against the clock, a judge,
//! private words, a shared drawing and a push along a table. It is played from its
//! own file.

use serde_json::{json, Value};

use crate::projects::{published, Project};
use crate::table::*;

fn evening(seats: &[&str], dice: Dice) -> Project {
    let seats: Vec<Value> = (seats.iter())
        .map(|seat| json!({"id": seat, "name": capital(seat)}))
        .collect();
    // A designer starts from a copy, and the copy plays the same.
    let copy = json!({"id": "wet-evening", "name": "Wet evening"});
    let book = merged(shipped_book("saltglass-parlour"), copy);
    published(&book, dice, &json!(seats), &Value::Null)
}

/// Answer the one open question of this kind.
fn give(table: &Project, seat: &str, kind: &str, answer: Value) {
    let rows = table.view(seat)["actions"].clone();
    let row = rows.rows().iter().find(|row| row[kind].truthy());
    let row = row.unwrap_or_else(|| panic!("{seat} has no {kind}: {rows}"));
    table.play(row["id"].s(), seat, answer);
}

fn say(table: &Project, seat: &str, words: &str) {
    give(table, seat, "write", json!({ "text": words }));
}

fn wonder(table: &Project) -> [i64; 3] {
    ["ada", "bo", "cy"].map(|seat| table.balance("wonder", seat).as_i64().unwrap())
}

#[test]
fn the_best_tale_wins_and_a_riddle_is_counted_again() {
    let table = evening(&["ada", "bo", "cy"], Dice::Seed(1));
    table.engine.clock(1_000_000);
    table.play("oddity", "ada", json!({}));
    say(&table, "ada", "A bottle with a door in it");
    assert_eq!(table.view("bo")["timer"]["left"], 90_000);
    say(&table, "cy", "For letting the weather out");
    let read = |seat: &str| text(table.engine.ask(seat, "/api/state"));
    assert!(read("bo").contains("A bottle with a door in it"));
    for seat in ["ada", "bo"] {
        assert!(!read(seat).contains("letting the weather"), "{seat}");
    }
    table.reload();
    say(&table, "bo", "For very small guests");
    give(&table, "ada", "pick", json!({"picked": ["cy"]}));
    assert_eq!(wonder(&table), [0, 0, 2]);
    assert!(table.blocked("oddity", "ada").truthy());

    let marks = json!([{"points": [[10, 10], [60, 40]], "says": "A gull"}]);
    table.play("riddle", "ada", json!({}));
    give(&table, "ada", "sketch", json!({"picked": {"marks": marks}}));
    table.answer("Yes", "ada");
    table.answer("I agree", "bo");
    table.answer("I agree", "cy");
    assert_eq!(wonder(&table), [2, 0, 2]);
    table.play("recount", "ada", json!({}));
    table.answer("No", "ada");
    say(&table, "ada", "That was the last one");
    table.answer("I agree", "bo");
    table.answer("I agree", "cy");
    assert_eq!(wonder(&table), [0, 0, 2]);

    table.play("whisper", "ada", json!({}));
    say(&table, "ada", "mind the gull");
    assert!(read("bo").contains("mind the gull"));
    assert!(!read("cy").contains("mind the gull"));
    table.proof();
}

#[test]
fn nobody_is_waited_for_when_the_time_is_over() {
    let table = evening(&["ada", "bo", "cy"], Dice::Seed(1));
    table.engine.clock(1_000_000);
    table.play("oddity", "ada", json!({}));
    say(&table, "ada", "A comb for eels");
    for ms in (0..=92_000).step_by(4_000) {
        table.engine.clock(1_000_000 + ms);
        for seat in ["ada", "bo", "cy"] {
            table.view(seat);
        }
    }
    assert_eq!(wonder(&table), [1, 0, 0]);
    table.proof();
}

#[test]
fn three_rounds_end_the_evening_and_the_most_wonder_wins() {
    let table = evening(&["ada", "bo"], [6, 3].into());
    table.play("listen", "ada", json!({}));
    table.answer("Deep", "ada");
    table.play("slide", "ada", json!({}));
    let push = json!({"picked": {"from": 100, "at": 100, "strength": 70}});
    give(&table, "ada", "launch", push);
    let slid = table.view("bo")["pushed"][0]["pieces"][0]["points"].clone();
    let held = table.balance("wonder", "ada").as_i64().unwrap();
    assert_eq!(held, 3 + slid.as_i64().unwrap_or(0));
    for round in 0..3 {
        if round > 0 {
            table.play("end-turn", "ada", json!({}));
        } else {
            table.play("end-turn", "ada", json!({}));
            table.play("listen", "bo", json!({}));
            table.answer("Near", "bo");
        }
        table.play("end-turn", "bo", json!({}));
    }
    let score = table.view("bo")["score"].clone();
    let says = format!("The storm is over. Ada wins with {held}.");
    assert_eq!(
        (&score["over"], &score["says"]),
        (&json!(true), &json!(says))
    );
    table.proof();
}
