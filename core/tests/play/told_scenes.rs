//! M16. Players add to the story, the others agree, and only what is agreed to
//! opens what comes next.

use serde_json::{json, Value};

use crate::journeys::journey_book;
use crate::table::*;
use crate::written::*;

const TELL: &str = "scene-city";
const AGAIN: &str = "reword-city";

/// A city the players make up: a trouble, then somebody behind it, who can only
/// be named once. What they agree on opens something to do.
fn city(agrees: &str, more: Value) -> Value {
    let said = |add: &str, not: bool| {
        let mut need = json!({"is": "said", "said": format!("city/{add}")});
        if not {
            need["not"] = json!(true);
        }
        need
    };
    let scene = json!({
        "id": "city", "label": "Tell the city", "agrees": agrees,
        "adds": [
            {"id": "trouble", "label": "A trouble",
             "gives": [{"do": "change", "resource": "store", "by": 1, "who": "self"}]},
            {"id": "villain", "label": "Who is behind it",
             "needs": [said("trouble", false), said("villain", true)],
             "gives": [{"do": "clock", "track": "tide", "by": 1}]}
        ]
    });
    journey_book(
        &json!({
            "travel": {"start": "quay"},
            "scenes": [merged(scene, more)],
            "doings": [{"id": "accuse", "label": "Accuse them", "needs": [said("villain", false)],
                "gives": [{"do": "change", "resource": "coin", "by": 4}]}]
        }),
        json!({}),
    )
}

fn open(document: &Value, scene: Value) -> Table {
    let shelf = Shelf::new();
    let world = json!({"places": {"quay": {"name": "The quay"}}});
    let id = publish(&shelf, "book", document, json!({"world": world}));
    at_quay(&shelf, &id, scene, Dice::from([]))
}

fn answer(table: &Table, seat: &str, label: &str) {
    let panel = table.panel(seat);
    let row = panel["actions"]
        .rows()
        .iter()
        .find(|row| row["label"] == label);
    let id =
        row.unwrap_or_else(|| panic!("{label} is not among {}", panel["actions"]))["id"].clone();
    table.play(seat, id.s(), &[]);
}

fn story(table: &Table) -> Value {
    let rows = table.panel("bo")["journey"]["story"].clone();
    list(
        rows.rows()
            .iter()
            .map(|row| json!([row["words"], row["stands"]])),
    )
}

#[test]
fn only_what_is_agreed_to_opens_what_comes_next() {
    let table = open(&city("others", json!({})), json!({}));
    assert_eq!(
        table.offer("ada", "do-accuse")["blocked"],
        "Not until this is told: Who is behind it"
    );
    table.play("ada", TELL, &["The wells are salt"]);
    table.reload();
    // Whoever said it does not agree for the others.
    assert!(table.offer("ada", TELL)["blocked"]
        .s()
        .contains("Waiting for"));
    answer(&table, "bo", "I object");
    assert_eq!(story(&table), json!([["The wells are salt", false]]));
    assert_eq!(table.value("ada", "store"), 5);
    // Nothing can be built on it, so only a trouble can be told.
    table.play("bo", TELL, &["The bridge is out"]);
    answer(&table, "ada", "I agree");
    assert_eq!(table.value("ada", "store"), 6);

    table.play("ada", AGAIN, &["The wells are dry"]);
    answer(&table, "bo", "I agree");
    assert_eq!(
        story(&table),
        json!([["The wells are dry", true], ["The bridge is out", true]])
    );
    assert_eq!(table.value("ada", "store"), 7);

    table.play("bo", TELL, &["Who is behind it", "The harbour master"]);
    answer(&table, "ada", "I agree");
    assert_eq!(table.track("ada", "tide"), 1);
    assert_eq!(table.offer("ada", "do-accuse")["blocked"], "");
    table.replays();
}

#[test]
fn new_words_open_what_was_built_on_the_old_ones() {
    let table = open(&city("next", json!({})), json!({}));
    table.play("ada", TELL, &["The wells are salt"]);
    answer(&table, "bo", "I agree");
    table.play("bo", TELL, &["Who is behind it", "The salt guild"]);
    answer(&table, "ada", "I agree");
    assert_eq!(table.offer("ada", "do-accuse")["blocked"], "");

    // An objection to new words leaves the old ones, and what rests on them.
    table.play("ada", AGAIN, &["The wells are poisoned"]);
    answer(&table, "bo", "I object");
    assert_eq!(table.offer("ada", "do-accuse")["blocked"], "");
    table.play("ada", AGAIN, &["The wells are gone"]);
    answer(&table, "bo", "I agree");
    assert_eq!(
        story(&table),
        json!([["The wells are gone", true], ["The salt guild", false]])
    );
    assert!(table.blocked("ada", "do-accuse"));
    // Agreed to again it stands again, and gives nothing twice.
    table.play("bo", AGAIN, &["The salt guild"]);
    answer(&table, "ada", "I agree");
    assert_eq!(table.offer("ada", "do-accuse")["blocked"], "");
    assert_eq!(table.track("ada", "tide"), 1);
    assert_eq!(table.value("ada", "store"), 6);
    table.replays();
}

#[test]
fn the_right_to_speak_goes_round() {
    let table = open(&city("nobody", json!({"round": true})), json!({}));
    table.play("bo", TELL, &["Fog"]);
    assert_eq!(
        table.panel("bo")["journey"]["voices"],
        json!([{"scene": "Tell the city", "seat": "Ada"}])
    );
    assert!(table.offer("bo", TELL).is_null());
    table.refuses(|| table.play("bo", TELL, &[]));
    table.reload();
    table.play("ada", TELL, &["A trouble", "Rats"]);
    assert!(table.offer("ada", TELL).is_null());
    assert_eq!(table.offer("bo", TELL)["blocked"], "");
    table.replays();
}

#[test]
fn a_scene_set_earlier_is_paid_for_and_undoes_nothing() {
    let more = json!({"earlier": true, "cost": [{"resource": "grit", "amount": 2}],
        "needs": [{"is": "fact", "fact": "gate-word", "not": true}]});
    let table = open(&city("gm", more), json!({}));
    let rules = |value: &str, command: &str| {
        let asked = table.ask("gm", "/api/state")["procedure_prompt"].clone();
        table.post(
            "gm",
            "/api/gm/act",
            json!({"op": "procedure_answer",
            "decision": asked["decision"], "value": value, "command_id": command}),
        );
    };
    table.play("ada", TELL, &["The gate shuts"]);
    rules("yes", "g1");
    table.play(
        "bo",
        TELL,
        &["A trouble", "We bribed the guard", "Before: The gate shuts"],
    );
    table.reload();
    rules("yes", "g2");
    let happened = table.panel("bo")["journey"]["story"].clone();
    // It happened first and was told second.
    assert_eq!(
        list(happened.rows().iter().map(|row| &row["id"])),
        json!([2, 1])
    );
    assert_eq!(table.value("bo", "grit"), 4);
    assert_eq!(table.value("bo", "store"), 7);
    table.replays();
}

/// Another game with other words: one player alone, and nobody to ask.
#[test]
fn a_lone_player_keeps_a_diary() {
    let authored = journey_book(
        &json!({"scenes": [{
            "id": "diary", "label": "Write in the diary", "asks": "What do you write?",
            "adds": [{"id": "day", "label": "A day", "gives": [{"do": "change", "resource": "coin", "by": 1}]}]
        }]}),
        json!({}),
    );
    let table = one_room(&authored, "diary", Value::Null, Dice::from([]));
    table.play("pc", "scene-diary", &["Rain again"]);
    assert_eq!(table.value("pc", "coin"), 4);
    assert_eq!(
        table.panel("pc")["journey"]["story"][0]["words"],
        "Rain again"
    );
}

#[test]
fn a_scene_that_cannot_be_told_is_not_published() {
    for (more, why) in [
        (json!({"adds": []}), "nothing a player may add"),
        (json!({"label": ""}), "name"),
        (
            json!({"adds": [{"id": "a", "label": "X"}, {"id": "b", "label": "X"}]}),
            "tell these apart",
        ),
        (
            json!({"needs": [{"is": "said", "said": "city/gone"}]}),
            "addition to the story this uses is gone",
        ),
    ] {
        let mut authored = city("gm", json!({}));
        authored["journeys"]
            .as_object_mut()
            .unwrap()
            .remove("travel");
        authored["journeys"]["scenes"][0].update(&more);
        let found = text(publication_errors(&authored));
        assert!(found.contains(why), "{why}: {found}");
    }
}

/// The same steps in a shipped game, under other names.
#[test]
fn a_shipped_game_is_told_line_by_line_until_a_name_can_be_said() {
    let shelf = Shelf::new();
    shelf.stock("lantern-struggle");
    let table = at_quay(&shelf, "lantern-struggle", json!({}), Dice::from([]));
    let say = "do-say-name";
    assert_eq!(
        table.offer("ada", say)["blocked"],
        "Not until this is told: The name it answers to"
    );
    table.play("ada", "scene-mark", &["A glazier"]);
    answer(&table, "bo", "I agree");
    for (seat, other, label, words) in [
        ("bo", "ada", "What it cost them", "Her sight"),
        ("ada", "bo", "The name it answers to", "Vesper"),
    ] {
        table.play(
            seat,
            "scene-mark",
            &[label, words, "After everything so far"],
        );
        table.reload();
        answer(&table, other, "I agree");
    }
    table.play("bo", say, &[]);
    assert_eq!(table.value("bo", "resolve"), 3);
    table.replays();
}
