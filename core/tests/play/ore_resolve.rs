//! Roll a pool of d10s and succeed on a matching set at the difficulty.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Sets_from finds matching faces of width at least 2. The best set whose height
//! meets the difficulty succeeds, and the detail keeps that width and height. No
//! set is a miss. Strike, hit location, shock, killing, and buying dice stay on
//! the catalog. ORE stays a Python builtin. Penalty dice stay there for this
//! decision.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

// A width-3 set of 2s misses difficulty 5. A width-2 set of 7s meets it.
fn miss() -> Value {
    json!([2, 2, 2, 9])
}

fn hit() -> Value {
    json!([7, 7, 2, 9])
}
const DIFFICULTY: i64 = 5;
// Seed 7's first 4d10 is 6,3,7,1 (no set). The next is 2,9,2,6 (width 2 height 2).
const SEATED_DIFFICULTY: i64 = 2;
const ADA_BODY: i64 = 2;
const BO_BODY: i64 = 3;
const ADA_FIGHT: i64 = 5;
const BO_FIGHT: i64 = 4;

fn party() -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 10,
            "max_hp": 10,
            "stats": {"Body": ADA_BODY, "Sense": 2},
            "skills": {"Fight": ADA_FIGHT}
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 9,
            "max_hp": 9,
            "stats": {"Body": BO_BODY, "Sense": 1},
            "skills": {"Fight": BO_FIGHT}
        }
    ])
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_reads_width_and_height_at_the_difficulty() {
    let doc = book("ore_resolve", json!({"difficulty": DIFFICULTY, "dice": 4}));
    assert_eq!(diagnose(&doc), json!([]));
    let resolve = by_id(&doc["procedures"], "resolve");
    let roll = &resolve["steps"][0];
    assert_eq!(
        *roll,
        json!({"op": "roll", "as": "die", "count": {"lit": 4}, "sides": 10, "mode": "sum"})
    );
    assert_eq!(
        resolve["steps"][1]["value"],
        json!({"read": "die", "reading": "width", "at": {"ref": "value.difficulty"}})
    );
    assert_eq!(
        resolve["steps"][2]["value"],
        json!({"read": "die", "reading": "height", "at": {"ref": "value.difficulty"}})
    );
    let grant = resolve["steps"]
        .rows()
        .iter()
        .find(|step| step["op"] == "branch" && step["when"] == json!({"ref": "success"}))
        .unwrap()
        .clone();
    assert_eq!(
        grant["then"],
        json!([{"op": "adjust", "resource": "mark", "amount": {"lit": 1}}])
    );
    assert!(!grant["else"].truthy());
    let profile = json!({
        "id": "ore-resolve",
        "name": "ORE resolve",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "resolve");
    assert_eq!(stored["steps"][0]["mode"], "sum");
    assert_eq!(stored["steps"][0]["count"], json!({"lit": 4}));
    assert_eq!(stored["steps"][0]["sides"], 10);
    assert_eq!(stored["steps"][1]["value"]["reading"], "width");
    assert_eq!(stored["steps"][2]["value"]["reading"], "height");

    // A wider short set must lose to a narrower tall set at the difficulty.
    let mixed = run(
        &book("ore_resolve", json!({"difficulty": DIFFICULTY, "dice": 5})),
        "resolve",
        json!({}),
        json!({"force": {"die": [2, 2, 2, 7, 7]}, "actor": "ada"}),
    );
    assert!(mixed["outputs"].on("success"));
    assert_eq!(mixed["outputs"]["width"], 2);
    assert_eq!(mixed["outputs"]["height"], 7);
    assert_eq!(mixed["outputs"]["mark"], 1);

    let missed = run(
        &doc,
        "resolve",
        json!({}),
        json!({"force": {"die": miss()}, "actor": "ada"}),
    );
    assert!(missed["outputs"].off("success"));
    assert_eq!(missed["outputs"]["width"], 0);
    assert_eq!(missed["outputs"]["height"], 0);
    assert_eq!(missed["outputs"]["mark"], 0);
    assert_eq!(*kept_by(&missed, "ada", "hp"), 10);
    assert_eq!(*kept_by(&missed, "ada", "mark"), 0);

    let made = run(
        &doc,
        "resolve",
        json!({}),
        json!({"force": {"die": hit()}, "actor": "ada"}),
    );
    assert!(made["outputs"].on("success"));
    assert_eq!(made["outputs"]["width"], 2);
    assert_eq!(made["outputs"]["height"], 7);
    assert_eq!(made["outputs"]["mark"], 1);
    assert_eq!(*kept_by(&made, "ada", "hp"), 10);
    assert_eq!(*kept_by(&made, "ada", "mark"), 1);
}

fn open(shelf: &Shelf, campaign: &str, difficulty: i64) -> Table {
    let doc = book("ore_resolve", json!({"difficulty": difficulty, "dice": 4}));
    shelf.save(json!({
        "id": "ore-resolve",
        "name": "ORE resolve",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Yard",
        "ruleset": "ore-resolve",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party()
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_marks_one_seat_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "ore-rust", SEATED_DIFFICULTY);
    let offer = engine.offer("ada", "resolve");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 9);

    // Seed 7: 6,3,7,1 misses. 2,9,2,6 is a set of 2s at difficulty 2.
    engine.roll_with(Dice::Seed(7));
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "resolve",
            json!({"target": "ada", "command_id": "resolve-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);

    let missed = engine.act("ada", "resolve", json!({"command_id": "resolve-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(missed["roll"], 17);
    assert_eq!(engine.thrown(), json!([6, 3, 7, 1]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["skills"]["Fight"], ADA_FIGHT);
    assert_eq!(engine.sheet("bo")["skills"]["Fight"], BO_FIGHT);
    assert_eq!(engine.sheet("bo")["hp"], 9);

    let made = engine.act("bo", "resolve", json!({"command_id": "resolve-hit"}));
    assert!(made.on("hit"));
    assert_eq!(made["roll"], 19);
    assert_eq!(engine.thrown(), json!([6, 3, 7, 1, 2, 9, 2, 6]));
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 9);
    assert_eq!(engine.sheet("bo")["stats"]["Body"], BO_BODY);
    assert_eq!(engine.sheet("ada")["stats"]["Body"], ADA_BODY);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 0);
    assert_eq!(restored.value("bo", "mark"), 1);
    assert_eq!(restored.value("ada", "hp"), 10);
    assert_eq!(restored.value("bo", "hp"), 10);
}
