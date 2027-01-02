//! M16. Projects that take more than one sitting, and time away to do them in.

use serde_json::{json, Value};

use crate::journeys::journey_book;
use crate::table::*;
use crate::written::*;

fn open(section: Value, dice: Dice) -> Table {
    let shelf = Shelf::new();
    let world = json!({"places": {"quay": {"name": "The quay"}}});
    let all = merged(json!({"travel": {"start": "quay"}}), section);
    let document = journey_book(&all, json!({}));
    let id = publish(&shelf, "book", &document, json!({"world": world}));
    at_quay(&shelf, &id, json!({}), dice)
}

fn shown(table: &Table, seat: &str, key: &str) -> Value {
    table.panel(seat)["journey"][key].clone()
}

fn change(resource: &str, by: i64, who: &str) -> Value {
    json!({"do": "change", "resource": resource, "by": by, "who": who})
}

fn winter() -> Value {
    json!({
        "projects": [
            {"id": "boat", "label": "Mend the boat", "common": true, "length": 4,
             "work": {"label": "Work on the boat"}, "most": 1,
             "helps": {"label": "Hold the planks"},
             "stages": [{"at": 2, "label": "It floats", "gives": [change("store", 1, "self")]}],
             "finished": [change("grit", 1, "self")]},
            {"id": "book", "label": "Write a book", "length": 5, "adds": 2, "slips": 1, "again": true,
             "begins": {"label": "Begin a book"}, "resumes": {"label": "Find the pages"},
             "work": {"label": "Write", "check": {"dice": {"count": 1, "sides": 20}, "against": 10}},
             "helps": {"label": "Read it over"}, "finished": [change("coin", 5, "self")]}
        ],
        "time_away": {"label": "Week", "begins": {"label": "Go home"}, "parts": 3, "each": 1,
            "pastimes": [{"id": "sleep", "label": "Sleep", "gives": [change("grit", 1, "self")]}],
            "each_part": [change("store", -1, "self")],
            "back": [change("coin", -1, "self")]},
        "doings": [
            {"id": "fire", "label": "Start a fire", "gives": [{"do": "project", "project": "book", "halt": true}]},
            {"id": "sail", "label": "Sail", "needs": [{"is": "project", "project": "boat", "finished": true}]}]
    })
}

#[test]
fn a_helper_is_busy_once_and_two_projects_come_on() {
    let table = open(winter(), Dice::from([15, 15, 15]));
    table.play("ada", "plan-book", &[]);
    // Nobody works until there is time for it.
    assert!(table.offer("ada", "labour-book").is_null());
    table.play("ada", "away-time", &[]);
    assert_eq!(
        shown(&table, "ada", "away"),
        json!(["Week 1 of 3, 1 thing left to do"])
    );
    table.play("bo", "assist-book", &[]);
    table.reload();
    for overlapping in ["assist-boat", "labour-boat", "while-sleep"] {
        let why = table.offer("bo", overlapping)["blocked"].clone();
        assert_eq!(why, "You have no time left for that", "{overlapping}");
        table.refuses(|| table.play("bo", overlapping, &[]));
    }
    table.play("ada", "labour-book", &[]);
    // A helper makes it three, and the week ends as nobody has time left.
    assert_eq!(
        shown(&table, "bo", "projects"),
        json!(["Mend the boat, 0 of 4", "Ada: Write a book, 3 of 5"])
    );
    assert_eq!(
        shown(&table, "bo", "away"),
        json!(["Week 2 of 3, 1 thing left to do"])
    );
    assert_eq!(table.value("ada", "store"), 4);

    table.play("bo", "labour-boat", &[]);
    // It is interrupted, and only what remains is left to do.
    table.play("ada", "do-fire", &[]);
    assert_eq!(
        table.offer("ada", "labour-book")["blocked"],
        "This was interrupted"
    );
    assert!(table.offer("bo", "assist-book").is_null());
    table.play("ada", "rest-time", &[]);
    table.play("ada", "resume-book", &[]);
    table.play("bo", "labour-boat", &[]);
    // The boat floats once. Ada's book is done, and the time away ends.
    table.play("ada", "labour-book", &[]);
    assert_eq!(
        shown(&table, "ada", "projects"),
        json!(["Mend the boat, 2 of 4", "Write a book, finished"])
    );
    assert!(shown(&table, "ada", "away").is_null());
    assert_eq!(table.value("ada", "store"), 3);
    assert_eq!(table.value("ada", "coin"), 7);
    assert_eq!(table.value("bo", "coin"), 2);
    assert_eq!(
        table.offer("ada", "do-sail")["blocked"],
        "Needs this finished: Mend the boat"
    );
    // Another book can be begun, and the boat cannot.
    table.play("ada", "plan-book", &[]);
    table.replays();
}

#[test]
fn a_helper_who_leaves_helps_no_more_and_a_slip_gives_nothing_twice() {
    let section = json!({"projects": [
        {"id": "wall", "label": "Raise a wall", "length": 9, "adds": 1, "helped": 3, "slips": 2, "most": 1,
         "work": {"label": "Lay stones", "check": {"dice": {"count": 1, "sides": 20}, "against": 10}},
         "helps": {"label": "Carry stones"},
         "stages": [{"at": 3, "label": "Knee high", "gives": [change("coin", 1, "self")]}]}]});
    let table = open(section, Dice::from([15, 5, 15, 15, 5]));
    table.play("bo", "assist-wall", &[]);
    assert!(table.offer("bo", "assist-wall").is_null());
    table.play("ada", "labour-wall", &[]);
    assert_eq!(
        shown(&table, "ada", "projects"),
        json!(["Raise a wall, 4 of 9"])
    );
    assert_eq!(table.value("ada", "coin"), 4);
    table.play("ada", "labour-wall", &[]);
    table.play("ada", "labour-wall", &[]);
    table.reload();
    assert_eq!(
        shown(&table, "ada", "projects"),
        json!(["Raise a wall, 3 of 9"])
    );
    assert_eq!(table.value("ada", "coin"), 4);
    // Bo's own wall is another one.
    table.play("bo", "labour-wall", &[]);
    assert_eq!(
        shown(&table, "bo", "projects"),
        json!(["Ada: Raise a wall, 3 of 9", "Raise a wall, 1 of 9"])
    );
    table.replays();
}

#[test]
fn work_that_cannot_be_done_is_not_published() {
    for (path, more, why) in [
        (
            "book",
            json!({"length": 0}),
            "finished before anybody works",
        ),
        (
            "book",
            json!({"resumes": null}),
            "nobody can take it up again",
        ),
        ("book", json!({"adds": 0, "helps": null}), "never finished"),
        ("boat", json!({"slips": 1}), "cannot fail"),
        ("boat", json!({"again": true}), "Nobody begins this"),
        (
            "boat",
            json!({"stages": [{"at": 4, "label": "End"}]}),
            "after the end",
        ),
        ("time", json!({"parts": 0}), "This never ends"),
        ("time", json!({"begins": null}), "any time away"),
        ("time", json!({"each": 0}), "Nobody can do anything in it"),
    ] {
        let mut section = winter();
        let at = match path {
            "time" => &mut section["time_away"],
            id => by_id_mut(&mut section["projects"], id),
        };
        *at = merged(at.clone(), more);
        let found = text(publication_errors(&journey_book(&section, json!({}))));
        assert!(found.contains(why), "{why}: {found}");
    }
}

/// A stage that advances the same project must not pay later stages or finish twice.
#[test]
fn a_stage_that_advances_the_same_project_pays_once() {
    let table = open(
        json!({"projects": [{
            "id": "boat", "label": "Mend the boat", "common": true, "length": 4, "adds": 2,
            "work": {"label": "Work on the boat"},
            "stages": [
                {"at": 2, "label": "It floats",
                 "gives": [{"do": "project", "project": "boat", "by": 2}]},
                {"at": 3, "label": "The seams hold", "gives": [change("store", 1, "self")]}
            ],
            "finished": [change("coin", 5, "self")]
        }]}),
        Dice::from([]),
    );
    let said = table.play("ada", "labour-boat", &[]);
    assert_eq!(
        said["says"],
        json!([
            "Mend the boat: It floats",
            "Mend the boat: The seams hold",
            "Finished: Mend the boat"
        ])
    );
    table.reload();
    assert_eq!(
        shown(&table, "ada", "projects"),
        json!(["Mend the boat, finished"])
    );
    assert_eq!(table.value("ada", "store"), 6);
    assert_eq!(table.value("ada", "coin"), 8);
    assert_eq!(table.value("bo", "coin"), 8);
    table.replays();
}

#[test]
fn a_stage_nested_advance_does_not_repay_later_rewards() {
    let table = open(
        json!({"projects": [{
            "id": "boat", "label": "Mend the boat", "common": true, "length": 5, "adds": 4,
            "work": {"label": "Work on the boat"},
            "stages": [
                {"at": 2, "label": "It floats",
                 "gives": [{"do": "project", "project": "boat", "by": 1}]},
                {"at": 4, "label": "The seams hold", "gives": [change("store", 1, "self")]}
            ],
            "finished": [change("coin", 5, "self")]
        }]}),
        Dice::from([]),
    );
    let said = table.play("ada", "labour-boat", &[]);
    assert_eq!(
        said["says"],
        json!([
            "Mend the boat: It floats",
            "Mend the boat: The seams hold",
            "Finished: Mend the boat"
        ])
    );
    assert_eq!(
        shown(&table, "ada", "projects"),
        json!(["Mend the boat, finished"])
    );
    assert_eq!(table.value("ada", "store"), 6);
    assert_eq!(table.value("ada", "coin"), 8);
    table.replays();
}

/// Ending time away in `each_part` must not open the next part.
#[test]
fn ending_time_away_in_a_part_does_not_reopen_it() {
    let table = open(
        json!({
            "time_away": {"label": "Week", "begins": {"label": "Go home"}, "parts": 3, "each": 1,
                "each_part": [{"do": "away", "ends": true}],
                "returns": {"label": "Go back"},
                "back": [change("coin", -1, "self")]}
        }),
        Dice::from([]),
    );
    table.play("ada", "away-time", &[]);
    table.play("ada", "rest-time", &[]);
    table.play("bo", "rest-time", &[]);
    table.reload();
    assert!(
        shown(&table, "ada", "away").is_null(),
        "{}",
        shown(&table, "ada", "away")
    );
    assert_eq!(table.value("ada", "coin"), 2);
    assert_eq!(table.value("bo", "coin"), 2);
    table.replays();
}
