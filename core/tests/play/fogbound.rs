//! A whole game on a board, from the rulebook that ships: keepers sail, hang
//! lamps, hide caches from each other and are scored when the last lamp is lit.

use serde_json::{json, Value};

use crate::projects::{published, Project};
use crate::table::*;

fn night() -> Project {
    published(
        &shipped_book("fogbound"),
        Dice::Seed(4),
        &Value::Null,
        &Value::Null,
    )
}

fn stands(table: &Project, seat: &str, piece: &str) -> Vec<String> {
    let board = table.view(seat)["boards"][0].clone();
    let own = |row: &&Value| row["owner"] == seat && row["id"].s().starts_with(piece);
    let rows = board["pieces"].rows().iter().filter(own);
    rows.filter(|row| row["at"].is_string())
        .map(|row| row["place"].s().to_string())
        .collect()
}

/// Press an action and give the answer that begins like this. Where there is only
/// one place to go, the rules take it without a question.
fn does(table: &Project, seat: &str, action: &str, answer: &str) {
    table.play(action, seat, json!({}));
    let open = table.answers(seat);
    if open.truthy() {
        let open = open.as_object().unwrap();
        let found = open.keys().find(|label| label.starts_with(answer));
        let found = found.unwrap_or_else(|| panic!("{answer}: {open:?}"));
        table.answer(found, seat);
    }
}

#[test]
fn a_night_is_played_from_the_first_lamp_to_the_dawn() {
    let table = night();
    table.refuse("light", "bo", json!({}));
    assert_eq!(
        table.blocked("sluice", "ada"),
        "Requirement not met",
        "only at Gull Rock"
    );
    does(&table, "ada", "bury", "");
    assert_eq!(stands(&table, "ada", "cache"), ["Lantern Quay"]);
    assert_eq!(table.balance("renown", "ada"), 2);
    let told = text(table.engine.ask("bo", "/api/state"));
    assert!(!told.contains("cache:ada"), "{told}");
    does(&table, "ada", "light", "Quay Sound");
    assert_ne!(table.blocked("sail", "ada"), "", "two things in a turn");
    table.play("end-turn", "ada", json!({}));

    does(&table, "bo", "light", "Gull Gap");
    does(&table, "bo", "sail", "Gull Rock");
    table.play("end-turn", "bo", json!({}));

    // Bo begins the second round, opens the Sandbar and goes over it.
    does(&table, "bo", "sluice", "");
    does(&table, "bo", "sail", "North Light");
    table.play("end-turn", "bo", json!({}));
    assert_eq!(stands(&table, "ada", "boat"), ["Lantern Quay"]);
    does(&table, "ada", "sail", "Salt Market");
    does(&table, "ada", "trade", "");
    table.play("end-turn", "ada", json!({}));
    assert_eq!(table.balance("oil", "ada"), 4);

    does(&table, "ada", "light", "the Salt Race");
    does(&table, "ada", "light", "Wreck Channel");
    table.play("end-turn", "ada", json!({}));
    does(&table, "bo", "light", "the Sandbar");
    does(&table, "bo", "light", "North Passage");
    table.play("end-turn", "bo", json!({}));

    does(&table, "bo", "trade", "");
    does(&table, "bo", "light", "Long Reach");
    table.play("end-turn", "bo", json!({}));
    assert_eq!(table.balance("renown", "ada"), 2);
    assert_eq!(table.balance("renown", "bo"), 0);
    does(&table, "ada", "sail", "the Wreck");
    does(&table, "ada", "light", "the Rip");

    let lamps = ["Quay Sound", "the Salt Race", "Wreck Channel", "the Rip"];
    assert_eq!(stands(&table, "ada", "lamp"), lamps);
    let lamps = ["Gull Gap", "the Sandbar", "North Passage", "Long Reach"];
    assert_eq!(stands(&table, "bo", "lamp"), lamps);
    // Ada has two lamps against one in the inner water and the middle to herself,
    // and the longest route, through four channels. Bo has the far water.
    assert_eq!(table.balance("renown", "ada"), 2 + 3 + 3 + 4);
    assert_eq!(table.balance("renown", "bo"), 3);
    table.proof();
}
