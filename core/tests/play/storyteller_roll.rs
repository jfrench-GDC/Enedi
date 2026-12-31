//! Roll a d10 pool and succeed on net successes at the difficulty.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Each face at or over the difficulty is a success. Ones cancel one success each.
//! Zero net with any ones is a botch and leaves the mark alone. A plain miss with
//! no ones also leaves the mark alone. Exploding tens, willpower, initiative, and
//! health penalties stay on the catalog. Soak is a separate seated decision.
//! Storyteller stays a Python builtin.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

// Faces with no successes and no ones miss. Ones with nothing left botch.
// Two successes with no ones mark. One success after a cancel still marks.
fn miss() -> Value {
    json!([2, 3, 4, 5, 2])
}

fn botch() -> Value {
    json!([1, 1, 2, 3, 4])
}

fn hit() -> Value {
    json!([6, 7, 2, 3, 4])
}

fn cancel_hit() -> Value {
    json!([1, 6, 7, 2, 3])
}

fn full_cancel() -> Value {
    json!([1, 1, 6, 2, 3])
}
const DIFFICULTY: i64 = 6;
// Seed 7's first 5d10 is 6,3,7,1,2 — at difficulty 7 that is a botch.
// The next five are 9,2,6,10,1 — one net success after the cancel.
const SEATED_DIFFICULTY: i64 = 7;
const ADA_DEX: i64 = 3;
const BO_DEX: i64 = 2;
const ADA_ATHLETICS: i64 = 2;
const BO_ATHLETICS: i64 = 3;

fn party() -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 10,
            "max_hp": 10,
            "attributes": {"Dexterity": ADA_DEX, "Stamina": 2, "Wits": 2},
            "skills": {"Athletics": ADA_ATHLETICS, "Brawl": 1}
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 9,
            "max_hp": 9,
            "attributes": {"Dexterity": BO_DEX, "Stamina": 1, "Wits": 1},
            "skills": {"Athletics": BO_ATHLETICS, "Brawl": 0}
        }
    ])
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_cancels_ones_and_leaves_a_botch_unmarked() {
    let doc = book(
        "storyteller_roll",
        json!({"difficulty": DIFFICULTY, "dice": 5}),
    );
    assert_eq!(diagnose(&doc), json!([]));
    let pool = by_id(&doc["procedures"], "roll");
    let roll = &pool["steps"][0];
    assert_eq!(
        *roll,
        json!({
            "op": "roll",
            "as": "die",
            "count": {"lit": 5},
            "sides": 10,
            "mode": "successes",
            "success_at": {"ref": "value.difficulty"},
            "cancel_ones": true
        })
    );
    assert!(!roll.has("instrument"));
    assert_eq!(
        pool["steps"][1]["value"],
        json!({"read": "die", "reading": "successes"})
    );
    assert_eq!(
        pool["steps"][2]["value"],
        json!({
            "calc": "sub",
            "of": [
                {"read": "die", "reading": "count", "at": {"lit": 1}},
                {"read": "die", "reading": "count", "at": {"lit": 2}}
            ]
        })
    );
    let grant = pool["steps"]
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
        "id": "storyteller-roll",
        "name": "Storyteller roll",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "roll");
    assert_eq!(stored["steps"][0]["mode"], "successes");
    assert!(stored["steps"][0].on("cancel_ones"));
    assert_eq!(stored["steps"][0]["count"], json!({"lit": 5}));
    assert!(!stored["steps"][0].has("instrument"));

    let missed = run(
        &doc,
        "roll",
        json!({}),
        json!({"force": {"die": miss()}, "actor": "ada"}),
    );
    assert!(missed["outputs"].off("success"));
    assert!(missed["outputs"].off("botch"));
    assert_eq!(missed["outputs"]["successes"], 0);
    assert_eq!(missed["outputs"]["ones"], 0);
    assert_eq!(missed["outputs"]["mark"], 0);
    assert_eq!(*kept_by(&missed, "ada", "hp"), 10);
    assert_eq!(*kept_by(&missed, "ada", "mark"), 0);

    let botched = run(
        &doc,
        "roll",
        json!({}),
        json!({"force": {"die": botch()}, "actor": "ada"}),
    );
    assert!(botched["outputs"].off("success"));
    assert!(botched["outputs"].on("botch"));
    assert_eq!(botched["outputs"]["successes"], 0);
    assert_eq!(botched["outputs"]["ones"], 2);
    assert_eq!(botched["outputs"]["mark"], 0);
    assert_eq!(*kept_by(&botched, "ada", "mark"), 0);

    let made = run(
        &doc,
        "roll",
        json!({}),
        json!({"force": {"die": hit()}, "actor": "ada"}),
    );
    assert!(made["outputs"].on("success"));
    assert!(made["outputs"].off("botch"));
    assert_eq!(made["outputs"]["successes"], 2);
    assert_eq!(made["outputs"]["ones"], 0);
    assert_eq!(made["outputs"]["mark"], 1);
    assert_eq!(*kept_by(&made, "ada", "hp"), 10);
    assert_eq!(*kept_by(&made, "ada", "mark"), 1);

    let cancelled = run(
        &doc,
        "roll",
        json!({}),
        json!({"force": {"die": cancel_hit()}, "actor": "ada"}),
    );
    assert!(cancelled["outputs"].on("success"));
    assert_eq!(cancelled["outputs"]["successes"], 1);
    assert_eq!(cancelled["outputs"]["ones"], 1);
    assert_eq!(cancelled["outputs"]["mark"], 1);

    let full = run(
        &doc,
        "roll",
        json!({}),
        json!({"force": {"die": full_cancel()}, "actor": "ada"}),
    );
    assert!(full["outputs"].off("success"));
    assert!(full["outputs"].on("botch"));
    assert_eq!(full["outputs"]["successes"], 0);
    assert_eq!(full["outputs"]["ones"], 2);
    assert_eq!(full["outputs"]["mark"], 0);
}

fn open(shelf: &Shelf, campaign: &str, difficulty: i64) -> Table {
    let doc = book(
        "storyteller_roll",
        json!({"difficulty": difficulty, "dice": 5}),
    );
    shelf.save(json!({
        "id": "storyteller-roll",
        "name": "Storyteller roll",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Yard",
        "ruleset": "storyteller-roll",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party()
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_marks_one_seat_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "storyteller-rust", SEATED_DIFFICULTY);
    let offer = engine.offer("ada", "roll");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 9);

    // Seed 7: 6,3,7,1,2 botches at difficulty 7. 9,2,6,10,1 nets one.
    engine.roll_with(Dice::Seed(7));
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "roll",
            json!({"target": "ada", "command_id": "roll-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);

    let missed = engine.act("ada", "roll", json!({"command_id": "roll-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(missed["roll"], 19);
    assert_eq!(engine.thrown(), json!([6, 3, 7, 1, 2]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["skills"]["Athletics"], ADA_ATHLETICS);
    assert_eq!(engine.sheet("bo")["skills"]["Athletics"], BO_ATHLETICS);
    assert_eq!(engine.sheet("bo")["hp"], 9);

    let made = engine.act("bo", "roll", json!({"command_id": "roll-hit"}));
    assert!(made.on("hit"));
    assert_eq!(made["roll"], 28);
    assert_eq!(engine.thrown(), json!([6, 3, 7, 1, 2, 9, 2, 6, 10, 1]));
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 9);
    assert_eq!(engine.sheet("bo")["attributes"]["Dexterity"], BO_DEX);
    assert_eq!(engine.sheet("ada")["attributes"]["Dexterity"], ADA_DEX);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 0);
    assert_eq!(restored.value("bo", "mark"), 1);
    assert_eq!(restored.value("ada", "hp"), 10);
    assert_eq!(restored.value("bo", "hp"), 10);
}
