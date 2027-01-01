//! Explode a d10 pool: faces at the again threshold draw another die.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! When again is set, faces at or over that threshold explode and ones do not
//! cancel. This seat rolls the extra dice on the procedure path. Catalog builtin
//! campaigns still expand explode dice in Python. Initiative and health stay
//! catalog. Storyteller stays a Python builtin.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

// Procedure pool is three dice. Catalog system_check uses Dex+Athletics (5).
fn miss() -> Value {
    json!([2, 3, 4])
}

fn hit() -> Value {
    json!([9, 8, 7])
}

fn explode() -> Value {
    json!([10, 9, 7])
}

fn ones_keep() -> Value {
    json!([1, 10, 8])
}
const DIFFICULTY: i64 = 8;
const AGAIN: i64 = 10;
// Seed 7's first 3d10 is 6,3,7 — miss at difficulty 8.
// The next three are 1,2,9 — one success, no explode face.
const SEATED_DIFFICULTY: i64 = 8;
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
fn the_procedure_counts_again_faces_as_extra_successes() {
    let doc = book(
        "storyteller_explode",
        json!({"difficulty": DIFFICULTY, "again": AGAIN, "dice": 3}),
    );
    assert_eq!(diagnose(&doc), json!([]));
    let pool = by_id(&doc["procedures"], "explode");
    let roll = &pool["steps"][0];
    assert_eq!(
        *roll,
        json!({
            "op": "roll",
            "as": "die",
            "count": {"lit": 3},
            "sides": 10,
            "mode": "successes",
            "success_at": {"ref": "value.difficulty"}
        })
    );
    assert!(!roll.has("cancel_ones"));
    assert!(!roll.has("again"));
    assert!(!roll.has("explode"));
    assert!(!roll.has("instrument"));
    assert_eq!(
        pool["steps"][1]["value"],
        json!({"read": "die", "reading": "successes"})
    );
    assert_eq!(
        pool["steps"][2]["value"],
        json!({"read": "die", "reading": "count", "at": {"ref": "value.again"}})
    );
    assert_eq!(
        pool["steps"][3]["value"],
        json!({"calc": "add", "of": [{"ref": "successes"}, {"ref": "exploded"}]})
    );
    assert_eq!(
        pool["steps"][4],
        json!({"op": "adjust", "resource": "exploded", "amount": {"ref": "exploded"}})
    );
    let grant = pool["steps"]
        .rows()
        .iter()
        .find(|step| step["op"] == "branch" && step["when"] == json!({"ref": "success"}))
        .unwrap()
        .clone();
    assert_eq!(
        grant["then"],
        json!([{"op": "adjust", "resource": "mark", "amount": {"ref": "total"}}])
    );
    assert!(!grant["else"].truthy());
    let profile = json!({
        "id": "storyteller-explode",
        "name": "Storyteller explode",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "explode");
    assert_eq!(stored["steps"][0]["mode"], "successes");
    assert!(!stored["steps"][0].has("cancel_ones"));
    assert_eq!(stored["steps"][0]["count"], json!({"lit": 3}));
    assert!(!stored["steps"][0].has("instrument"));

    let missed = run(
        &doc,
        "explode",
        json!({}),
        json!({"force": {"die": miss()}, "actor": "ada"}),
    );
    assert!(missed["outputs"].off("success"));
    assert_eq!(missed["outputs"]["successes"], 0);
    assert_eq!(missed["outputs"]["exploded"], 0);
    assert_eq!(missed["outputs"]["total"], 0);
    assert_eq!(missed["outputs"]["mark"], 0);
    assert_eq!(*kept_by(&missed, "ada", "hp"), 10);
    assert_eq!(*kept_by(&missed, "ada", "mark"), 0);
    assert_eq!(*kept_by(&missed, "ada", "exploded"), 0);

    let made = run(
        &doc,
        "explode",
        json!({}),
        json!({"force": {"die": hit()}, "actor": "ada"}),
    );
    assert!(made["outputs"].on("success"));
    assert_eq!(made["outputs"]["successes"], 2);
    assert_eq!(made["outputs"]["exploded"], 0);
    assert_eq!(made["outputs"]["total"], 2);
    assert_eq!(made["outputs"]["mark"], 2);
    assert_eq!(*kept_by(&made, "ada", "mark"), 2);
    assert_eq!(*kept_by(&made, "ada", "exploded"), 0);
    assert_eq!(*kept_by(&made, "ada", "hp"), 10);

    let boom = run(
        &doc,
        "explode",
        json!({}),
        json!({"force": {"die": explode()}, "actor": "ada"}),
    );
    assert!(boom["outputs"].on("success"));
    assert_eq!(boom["outputs"]["successes"], 2);
    assert_eq!(boom["outputs"]["exploded"], 1);
    assert_eq!(boom["outputs"]["total"], 3);
    assert_eq!(boom["outputs"]["mark"], 3);
    assert_eq!(*kept_by(&boom, "ada", "mark"), 3);
    assert_eq!(*kept_by(&boom, "ada", "exploded"), 1);

    let kept = run(
        &doc,
        "explode",
        json!({}),
        json!({"force": {"die": ones_keep()}, "actor": "ada"}),
    );
    assert!(kept["outputs"].on("success"));
    // Without cancel_ones, the 10 and 8 both count; the 1 does not cancel.
    assert_eq!(kept["outputs"]["successes"], 2);
    assert_eq!(kept["outputs"]["exploded"], 1);
    assert_eq!(kept["outputs"]["total"], 3);
    assert_eq!(kept["outputs"]["mark"], 3);
    assert_eq!(*kept_by(&kept, "ada", "mark"), 3);
    assert_eq!(*kept_by(&kept, "ada", "exploded"), 1);
}

#[test]
fn an_exploded_face_draws_another_die() {
    let doc = book(
        "storyteller_explode",
        json!({"difficulty": DIFFICULTY, "again": AGAIN, "dice": 3}),
    );
    let extra = by_id(&doc["procedures"], "explode")["steps"]
        .rows()
        .iter()
        .find(|step| {
            step["op"] == "branch"
                && step.has("then")
                && step["then"].rows().iter().any(|row| row["as"] == "extra")
        })
        .unwrap();
    assert_eq!(extra["then"][0]["again"], AGAIN);
    let boom = run(
        &doc,
        "explode",
        json!({}),
        json!({"force": {"die": explode(), "extra": [8]}, "actor": "ada"}),
    );
    assert_eq!(boom["captures"]["die"]["faces"], json!([10, 9, 7]));
    assert_eq!(boom["captures"]["extra"]["faces"], json!([8]));
    assert_eq!(boom["outputs"]["grown"], 3);
    let kept = run(
        &doc,
        "explode",
        json!({}),
        json!({"force": {"die": ones_keep(), "extra": [4]}, "actor": "ada"}),
    );
    assert_eq!(kept["captures"]["die"]["faces"], json!([1, 10, 8]));
    assert_eq!(kept["captures"]["extra"]["faces"], json!([4]));
    assert_eq!(kept["outputs"]["grown"], 2);
    assert_eq!(kept["outputs"]["successes"], 2);
}

#[test]
fn again_on_the_first_roll_appends_the_explode_face() {
    let doc = book(
        "storyteller_again",
        json!({"difficulty": DIFFICULTY, "again": AGAIN, "dice": 3}),
    );
    assert_eq!(diagnose(&doc), json!([]));
    let pool = by_id(&doc["procedures"], "explode");
    assert_eq!(
        pool["steps"][3],
        json!({"op": "adjust", "resource": "exploded", "amount": {"ref": "exploded"}})
    );
    let host = compile_profile(&json!({
        "id": "storyteller-again",
        "name": "Storyteller again",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    }));
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "explode");
    assert_eq!(stored["steps"][0]["again"], AGAIN);
    let boom = run(
        &doc,
        "explode",
        json!({}),
        json!({"force": {"die": explode(), "die.explode": [8]}, "actor": "ada"}),
    );
    assert_eq!(boom["captures"]["die"]["faces"], json!([10, 9, 7, 8]));
    assert_eq!(boom["outputs"]["successes"], 3);
    let kept = run(
        &doc,
        "explode",
        json!({}),
        json!({"force": {"die": ones_keep(), "die.explode": [4]}, "actor": "ada"}),
    );
    assert_eq!(kept["captures"]["die"]["faces"], json!([1, 10, 8, 4]));
    assert_eq!(kept["outputs"]["mark"], 2);
    assert_eq!(*kept_by(&kept, "ada", "mark"), 2);
}

fn open(shelf: &Shelf, campaign: &str, difficulty: i64, again: i64, dice: i64) -> Table {
    let doc = book(
        "storyteller_explode",
        json!({"difficulty": difficulty, "again": again, "dice": dice}),
    );
    shelf.save(json!({
        "id": "storyteller-explode",
        "name": "Storyteller explode",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Yard",
        "ruleset": "storyteller-explode",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party()
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_marks_one_seat_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(
        shelf,
        "storyteller-explode-rust",
        SEATED_DIFFICULTY,
        AGAIN,
        3,
    );
    let offer = engine.offer("ada", "explode");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "exploded"), 0);
    assert_eq!(engine.value("bo", "exploded"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 9);

    // Seed 7: 6,3,7 misses at difficulty 8. 1,2,9 nets one with no ten.
    engine.roll_with(Dice::Seed(7));
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "explode",
            json!({"target": "ada", "command_id": "explode-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);

    let missed = engine.act("ada", "explode", json!({"command_id": "explode-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(missed["roll"], 16);
    assert_eq!(engine.thrown(), json!([6, 3, 7]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "exploded"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "exploded"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["skills"]["Athletics"], ADA_ATHLETICS);
    assert_eq!(engine.sheet("bo")["skills"]["Athletics"], BO_ATHLETICS);
    assert_eq!(engine.sheet("bo")["hp"], 9);

    let made = engine.act("bo", "explode", json!({"command_id": "explode-hit"}));
    assert!(made.on("hit"));
    assert_eq!(made["roll"], 12);
    assert_eq!(engine.thrown(), json!([6, 3, 7, 1, 2, 9]));
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(engine.value("bo", "exploded"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "exploded"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 9);
    assert_eq!(engine.sheet("bo")["attributes"]["Dexterity"], BO_DEX);
    assert_eq!(engine.sheet("ada")["attributes"]["Dexterity"], ADA_DEX);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 0);
    assert_eq!(restored.value("bo", "mark"), 1);
    assert_eq!(restored.value("ada", "exploded"), 0);
    assert_eq!(restored.value("bo", "exploded"), 0);
    assert_eq!(restored.value("ada", "hp"), 10);
    assert_eq!(restored.value("bo", "hp"), 10);
}

#[test]
fn a_new_campaign_rolls_the_extra_die() {
    let shelf = &Shelf::new();
    let engine = open(
        shelf,
        "storyteller-explode-again",
        SEATED_DIFFICULTY,
        AGAIN,
        9,
    );
    assert!(engine.offer("ada", "explode").off("blocked"));
    engine.roll_with(Dice::Seed(7));
    let made = engine.act("ada", "explode", json!({"command_id": "explode-again"}));
    assert!(made.on("hit"));
    assert_eq!(engine.thrown(), json!([6, 3, 7, 1, 2, 9, 2, 6, 10, 1]));
    assert_eq!(engine.value("ada", "exploded"), 1);
    assert_eq!(engine.value("ada", "mark"), 3);
    assert_eq!(engine.value("bo", "exploded"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "exploded"), 1);
    assert_eq!(restored.value("ada", "mark"), 3);
}

#[test]
fn a_grown_pool_marks_the_successes_including_the_extra_die() {
    let shelf = &Shelf::new();
    let doc = book(
        "storyteller_again",
        json!({"difficulty": SEATED_DIFFICULTY, "again": AGAIN, "dice": 9}),
    );
    shelf.save(json!({
        "id": "storyteller-again",
        "name": "Storyteller again",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": "storyteller-again-rust",
        "title": "Yard",
        "ruleset": "storyteller-again",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party()
    });
    let engine = shelf.table(&scene, "storyteller-again-rust", 7, Dice::Faces(vec![]));
    engine.roll_with(Dice::Seed(7));
    let made = engine.act("ada", "explode", json!({"command_id": "explode-grown"}));
    assert!(made.on("hit"));
    assert_eq!(engine.thrown(), json!([6, 3, 7, 1, 2, 9, 2, 6, 10, 1]));
    assert_eq!(engine.value("ada", "mark"), 2);
    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 2);
}
