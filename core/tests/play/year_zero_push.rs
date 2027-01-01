//! Push a Year Zero pool: take attribute damage, then count hits on a re-roll.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! engines.pool.roll counts faces at or over success_on. The generated push adds
//! one attribute_damage and re-rolls. A miss still keeps that damage. Skill tests
//! and healing stay on the catalog. Year Zero stays an authored pool family.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

// No sixes. One six meets need 1.
fn miss() -> Value {
    json!([1, 2, 3, 4])
}

fn hit() -> Value {
    json!([6, 2, 3, 4])
}
const SUCCESS_ON: i64 = 6;
const NEED: i64 = 1;
// Seed 7's first 4d6 is 3,2,4,6 (one hit). The next is 1,1,5,1 (no hit).
const ADA_STR: i64 = 3;
const BO_STR: i64 = 2;
const ADA_FIGHT: i64 = 2;
const BO_FIGHT: i64 = 1;
const ADA_HP: i64 = 4;
const BO_HP: i64 = 5;

fn party() -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": ADA_HP,
            "max_hp": ADA_HP,
            "attributes": {"Strength": ADA_STR, "Agility": 2, "Wits": 3, "Empathy": 2},
            "skills": {"Fight": ADA_FIGHT, "Scout": 1}
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": BO_HP,
            "max_hp": BO_HP,
            "attributes": {"Strength": BO_STR, "Agility": 3, "Wits": 2, "Empathy": 1},
            "skills": {"Fight": BO_FIGHT, "Scout": 2}
        }
    ])
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_costs_damage_then_counts_hits() {
    let doc = book(
        "year_zero_push",
        json!({"dice": 4, "success_on": SUCCESS_ON, "need": NEED}),
    );
    assert_eq!(diagnose(&doc), json!([]));
    let push = by_id(&doc["procedures"], "push");
    assert_eq!(
        push["steps"][0],
        json!({"op": "adjust", "resource": "attribute_damage", "amount": {"lit": 1}})
    );
    assert_eq!(
        push["steps"][1],
        json!({"op": "roll", "as": "die", "count": {"lit": 4}, "sides": 6, "mode": "sum"})
    );
    assert_eq!(
        push["steps"][2]["value"],
        json!({"read": "die", "reading": "count", "at": {"ref": "value.success_on"}})
    );
    let grant = push["steps"]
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
        "id": "year-zero-push",
        "name": "Year Zero push",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "push");
    assert_eq!(stored["steps"][0]["resource"], "attribute_damage");
    assert_eq!(stored["steps"][1]["mode"], "sum");
    assert_eq!(stored["steps"][1]["count"], json!({"lit": 4}));
    assert_eq!(stored["steps"][1]["sides"], 6);
    assert_eq!(stored["steps"][2]["value"]["reading"], "count");

    let missed = run(
        &doc,
        "push",
        json!({}),
        json!({"force": {"die": miss()}, "actor": "ada"}),
    );
    assert!(missed["outputs"].off("success"));
    assert_eq!(missed["outputs"]["hits"], 0);
    assert_eq!(missed["outputs"]["total"], 0);
    assert_eq!(missed["outputs"]["mark"], 0);
    assert_eq!(missed["outputs"]["attribute_damage"], 1);
    assert_eq!(*kept_by(&missed, "ada", "mark"), 0);
    assert_eq!(*kept_by(&missed, "ada", "attribute_damage"), 1);
    assert_eq!(*kept_by(&missed, "ada", "hp"), ADA_HP);

    let made = run(
        &doc,
        "push",
        json!({}),
        json!({"force": {"die": hit()}, "actor": "ada"}),
    );
    assert!(made["outputs"].on("success"));
    assert_eq!(made["outputs"]["hits"], 1);
    assert_eq!(made["outputs"]["total"], 1);
    assert_eq!(made["outputs"]["mark"], 1);
    assert_eq!(made["outputs"]["attribute_damage"], 1);
    assert_eq!(*kept_by(&made, "ada", "mark"), 1);
    assert_eq!(*kept_by(&made, "ada", "attribute_damage"), 1);
    assert_eq!(*kept_by(&made, "ada", "hp"), ADA_HP);
}

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book(
        "year_zero_push",
        json!({"dice": 4, "success_on": SUCCESS_ON, "need": NEED}),
    );
    shelf.save(json!({
        "id": "year-zero-push",
        "name": "Year Zero push",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Ridge",
        "ruleset": "year-zero-push",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party()
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_costs_damage_on_miss_and_leaves_the_other_seat() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "year-zero-rust");
    let offer = engine.offer("ada", "push");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "attribute_damage"), 0);
    assert_eq!(engine.value("bo", "attribute_damage"), 0);
    assert_eq!(engine.value("ada", "hp"), ADA_HP);
    assert_eq!(engine.value("bo", "hp"), ADA_HP);
    assert_eq!(engine.sheet("ada")["hp"], ADA_HP);
    assert_eq!(engine.sheet("bo")["hp"], BO_HP);

    // Seed 7: 3,2,4,6 hits. 1,1,5,1 misses and still costs damage.
    engine.roll_with(Dice::Seed(7));
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "push",
            json!({"target": "ada", "command_id": "push-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "attribute_damage"), 0);

    let made = engine.act("ada", "push", json!({"command_id": "push-hit"}));
    assert!(made.on("hit"));
    assert_eq!(engine.thrown(), json!([3, 2, 4, 6]));
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("ada", "attribute_damage"), 1);
    assert_eq!(engine.value("ada", "hp"), ADA_HP);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "attribute_damage"), 0);
    assert_eq!(engine.value("bo", "hp"), ADA_HP);
    assert_eq!(engine.sheet("ada")["skills"]["Fight"], ADA_FIGHT);
    assert_eq!(engine.sheet("bo")["skills"]["Fight"], BO_FIGHT);
    assert_eq!(engine.sheet("bo")["hp"], BO_HP);

    let missed = engine.act("bo", "push", json!({"command_id": "push-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(engine.thrown(), json!([3, 2, 4, 6, 1, 1, 5, 1]));
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "attribute_damage"), 1);
    assert_eq!(engine.value("bo", "hp"), ADA_HP);
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("ada", "attribute_damage"), 1);
    assert_eq!(engine.value("ada", "hp"), ADA_HP);
    assert_eq!(engine.sheet("ada")["hp"], ADA_HP);
    assert_eq!(engine.sheet("bo")["hp"], BO_HP);
    assert_eq!(engine.sheet("bo")["attributes"]["Strength"], BO_STR);
    assert_eq!(engine.sheet("ada")["attributes"]["Strength"], ADA_STR);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 1);
    assert_eq!(restored.value("bo", "mark"), 0);
    assert_eq!(restored.value("ada", "attribute_damage"), 1);
    assert_eq!(restored.value("bo", "attribute_damage"), 1);
    assert_eq!(restored.value("ada", "hp"), ADA_HP);
    assert_eq!(restored.value("bo", "hp"), ADA_HP);
}
