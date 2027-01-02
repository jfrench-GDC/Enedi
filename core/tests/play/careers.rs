//! M16. Terms are served once, advances are bought once, and an attempt is
//! marked by how hard it was for the character who made it then.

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

/// Two careers that sell some of the same things. `coin` opens at 3.
fn service() -> Value {
    let d20 = |against: i64| json!({"dice": {"count": 1, "sides": 20}, "against": against});
    json!({
        "careers": [
            {"id": "sailor", "label": "Sailor", "least": 1, "requires": ["ropes"], "exits": ["mate"],
             "joins": {"label": "Sign on", "check": d20(5)},
             "serves": {"label": "A year at sea", "check": d20(8),
                "success": [{"do": "change", "resource": "coin", "by": 2}],
                "failure": [{"do": "table", "table": "mishap"}]},
             "leaves": {"label": "Sign off", "cost": [{"resource": "coin", "amount": 1}],
                "gives": [{"do": "change", "resource": "store", "by": 1}]}},
            {"id": "mate", "label": "Mate", "later": true},
            {"id": "clerk", "label": "Clerk"}
        ],
        "advances": [
            {"id": "ropes", "label": "Know the ropes", "careers": ["sailor", "mate"],
             "cost": [{"resource": "coin", "amount": 1}],
             "gives": [{"do": "change", "resource": "grit", "by": 1}]},
            {"id": "sums", "label": "Do sums", "careers": ["clerk"]}
        ],
        "tables": [{"id": "mishap", "label": "Mishap", "dice": {"count": 1, "sides": 6}, "rows": [
            {"from": 1, "to": 3, "label": "A storm takes the ship",
             "gives": [{"do": "change", "resource": "grit", "by": -1}, {"do": "dismiss"}]},
            {"from": 4, "to": 6, "label": "A hard winter", "gives": [{"do": "change", "resource": "grit", "by": -1}]}]}],
        "doings": [{"id": "steer", "label": "Steer", "needs": [{"is": "advance", "advance": "ropes"}],
                    "gives": [{"do": "change", "resource": "store", "by": 1}]},
                   {"id": "yarn", "label": "Spin a yarn",
                    "needs": [{"is": "career", "career": "sailor", "terms": 1, "past": true}]}]
    })
}

#[test]
fn a_career_is_finished_before_it_is_left_and_what_it_taught_stays() {
    let table = open(service(), Dice::from([15, 15]));
    // Nobody begins as a mate.
    assert!(table.offer("ada", "join-mate").is_null());
    assert!(table.offer("ada", "advance-ropes").is_null());
    table.play("ada", "join-sailor", &[]);
    assert!(table.offer("ada", "join-clerk").is_null());
    assert_eq!(
        table.offer("ada", "leave-sailor")["blocked"],
        "Serve 1 term first"
    );
    table.play("ada", "serve-sailor", &[]);
    assert_eq!(table.value("ada", "coin"), 5);
    assert_eq!(
        table.offer("ada", "leave-sailor")["blocked"],
        "First take: Know the ropes"
    );
    table.refuses(|| table.play("ada", "leave-sailor", &[]));
    table.play("ada", "advance-ropes", &[]);
    table.refuses(|| table.play("ada", "advance-ropes", &[]));
    table.reload();
    table.play("ada", "leave-sailor", &[]);
    assert_eq!(table.value("ada", "coin"), 3);

    // The next career sells it too, and it is not sold twice.
    assert!(table.offer("ada", "join-clerk").is_null());
    table.play("ada", "join-mate", &[]);
    assert!(table.offer("ada", "advance-ropes").is_null());
    assert_eq!(table.offer("ada", "do-steer")["blocked"], "");
    assert_eq!(table.offer("ada", "do-yarn")["blocked"], "");
    assert_eq!(
        shown(&table, "ada", "careers"),
        json!(["Mate, 0 terms", "Sailor, 1 term, left"])
    );
    assert_eq!(shown(&table, "ada", "advances"), json!(["Know the ropes"]));
    // Bo's life is another one.
    assert_eq!(table.offer("bo", "join-sailor")["blocked"], "");
    assert!(shown(&table, "bo", "careers").is_null());
    table.replays();
}

#[test]
fn a_failed_term_gives_nothing_and_is_not_rolled_again() {
    let table = open(service(), Dice::from([2, 15, 3, 5, 3, 2]));
    table.play("ada", "join-sailor", &[]);
    assert!(shown(&table, "ada", "careers").is_null());
    table.play("ada", "join-sailor", &[]);
    // A hard winter: the year counts for nothing, and the service goes on.
    table.play("ada", "serve-sailor", &[]);
    table.reload();
    assert_eq!(table.value("ada", "coin"), 3);
    assert_eq!(table.value("ada", "grit"), 5);
    assert_eq!(shown(&table, "ada", "careers"), json!(["Sailor, 0 terms"]));
    assert!(table.blocked("ada", "leave-sailor"));
    // The ship is gone, and nothing that leaving gives comes with it.
    table.play("ada", "serve-sailor", &[]);
    assert_eq!(
        shown(&table, "ada", "careers"),
        json!(["Sailor, 0 terms, dismissed"])
    );
    assert_eq!(table.value("ada", "store"), 5);
    table.refuses(|| table.play("ada", "serve-sailor", &[]));
    assert!(table.blocked("ada", "do-yarn"));
    assert_eq!(table.offer("ada", "join-mate")["blocked"], "");
    table.replays();
}

/// Climbing is learned by two easy climbs and a hard one. `grit` opens at 6.
fn climbs() -> Value {
    let climb = |id: &str, against: i64| {
        json!({"id": id, "label": title(id), "check": {"dice": {"count": 1, "sides": 20}, "against": against},
            "gives": [{"do": "mark", "study": "climbing"}]})
    };
    json!({
        "studies": [{"id": "climbing", "label": "Climb better", "ability": "grit",
            "levels": [{"id": "easy", "label": "Easy", "over": -5, "marks": 2},
                       {"id": "hard", "label": "Hard", "over": 5, "marks": 1}],
            "gives": [{"do": "change", "resource": "grit", "by": 1}]}],
        "doings": [climb("wall", 7), climb("tree", 7), climb("cliff", 11), climb("step", 0),
            {"id": "train", "label": "Train", "gives": [{"do": "change", "resource": "grit", "by": 3}]}]
    })
}

#[test]
fn an_attempt_keeps_how_hard_it_was_and_counts_once() {
    let table = open(climbs(), Dice::from([2, 15, 15, 15, 15]));
    assert_eq!(
        table.offer("ada", "study-climbing")["blocked"],
        "Needs 2 marked Easy, and there are 0"
    );
    // A hard one that fails still taught something.
    table.play("ada", "do-cliff", &[]);
    table.play("ada", "do-wall", &[]);
    table.play("ada", "do-wall", &[]);
    assert_eq!(
        shown(&table, "ada", "marks"),
        json!(["Climb better: 1 of 2 Easy, 1 of 1 Hard"])
    );
    // Too easy to learn from.
    table.play("ada", "do-step", &[]);
    table.refuses(|| table.play("ada", "study-climbing", &[]));
    table.play("ada", "do-train", &[]);
    table.reload();
    // The cliff would be easy now. It was hard when it was climbed.
    assert_eq!(
        shown(&table, "ada", "marks"),
        json!(["Climb better: 1 of 2 Easy, 1 of 1 Hard"])
    );
    table.play("ada", "do-tree", &[]);
    table.play("ada", "study-climbing", &[]);
    assert_eq!(table.value("ada", "grit"), 10);
    assert!(table.blocked("ada", "study-climbing"));
    assert!(shown(&table, "ada", "marks").is_null());
    table.replays();
}

/// Another game with other words: a novice in an order, with no dice at all.
#[test]
fn an_order_raises_its_novices_by_the_season() {
    let table = open(
        json!({
            "careers": [{"id": "novice", "label": "Novice", "most": 2, "least": 2,
                "serves": {"label": "Keep the vigil"}, "exits": ["elder"]},
                {"id": "elder", "label": "Elder", "later": true}],
            "advances": [{"id": "name", "label": "A name in the book"}],
            "studies": [{"id": "silence", "label": "Learn silence", "ability": "grit", "repeats": true,
                "levels": [{"id": "kept", "label": "Kept", "over": 0, "marks": 2}]}],
            "doings": [{"id": "hush", "label": "Say nothing",
                "gives": [{"do": "mark", "study": "silence", "at": 99}]}]
        }),
        Dice::from([]),
    );
    table.play("bo", "advance-name", &[]);
    assert!(table.offer("bo", "advance-name").is_null());
    table.play("bo", "join-novice", &[]);
    table.play("bo", "serve-novice", &[]);
    table.play("bo", "serve-novice", &[]);
    assert!(table.offer("bo", "serve-novice").is_null());
    table.play("bo", "leave-novice", &[]);
    table.play("bo", "join-elder", &[]);
    table.play("bo", "do-hush", &[]);
    table.play("bo", "do-hush", &[]);
    table.play("bo", "study-silence", &[]);
    table.replays();
}

#[test]
fn careers_that_cannot_work_are_not_published() {
    let career = |more: Value| {
        let base = json!({"id": "a", "label": "A"});
        json!({"careers": [merged(base, more)]})
    };
    let study = |more: Value| {
        let base = json!({"id": "s", "label": "S", "ability": "grit",
            "levels": [{"id": "x", "label": "X", "marks": 1}]});
        json!({"studies": [merged(base, more)],
            "doings": [{"id": "d", "label": "D", "gives": [{"do": "mark", "study": "s", "at": 1}]}]})
    };
    for (more, why) in [
        (career(json!({"later": true})), "nobody can ever reach it"),
        (career(json!({"least": 2})), "no way to serve one"),
        (
            career(json!({"least": 3, "most": 2, "serves": {"label": "T"}})),
            "long enough",
        ),
        (
            career(json!({"exits": ["gone"]})),
            "career this uses is gone",
        ),
        (
            career(json!({"requires": ["gone"]})),
            "advance this uses is gone",
        ),
        (
            merged(
                career(json!({"requires": ["r"]})),
                json!({"advances": [
                {"id": "r", "label": "R", "careers": ["b"]}]}),
            ),
            "does not offer",
        ),
        (study(json!({"levels": []})), "told to be one of these"),
        (
            study(json!({"levels": [{"id": "x", "label": "X"}]})),
            "no marks at all",
        ),
        (study(json!({"ability": "gone"})), "gone"),
        (
            merged(study(json!({})), json!({"doings": []})),
            "ever marks this",
        ),
        (
            json!({"doings": [{"id": "d", "label": "D", "gives": [{"do": "dismiss"}]}]}),
            "no career to end",
        ),
    ] {
        let found = text(publication_errors(&journey_book(&more, json!({}))));
        assert!(found.contains(why), "{why}: {found}");
    }
}

#[test]
fn a_shipped_game_has_a_bearer_and_a_dark_to_grow_used_to() {
    let shelf = Shelf::new();
    shelf.stock("lantern-struggle");
    let table = at_quay(&shelf, "lantern-struggle", json!({}), Dice::from([]));
    table.play("ada", "join-bearer", &[]);
    assert!(table.blocked("ada", "leave-bearer"));
    table.play("ada", "serve-bearer", &[]);
    table.play("ada", "advance-wick", &[]);
    assert!(table.offer("bo", "advance-wick").is_null());
    table.play("bo", "do-face-dark", &[]);
    assert!(table.blocked("bo", "study-dark"));
    table.reload();
    table.play("ada", "leave-bearer", &[]);
    assert_eq!(
        shown(&table, "ada", "careers"),
        json!(["Lantern bearer, 1 term, left"])
    );
    table.replays();
}
