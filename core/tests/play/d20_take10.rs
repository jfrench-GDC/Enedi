//! Treat the natural as 10, then add this seat's own sheet modifier.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! No die is rolled. A tie meets the difficulty. One point under leaves the sheet
//! and the other character alone. Attack, save, take 20, damage, initiative, and
//! opportunity stay on the catalog. d20 stays a Python builtin.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

const TARGET: i64 = 15;
const ADA_WIS: i64 = 4;
const BO_WIS: i64 = 5;
const ADA_STR: i64 = 9;
const BO_STR: i64 = 8;

fn party(ada_wis: i64, bo_wis: i64, ada_str: i64, bo_str: i64) -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 10,
            "max_hp": 10,
            "abilities": {"STR": ada_str, "WIS": ada_wis},
            "inventory": ["lantern"]
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 9,
            "max_hp": 9,
            "abilities": {"STR": bo_str, "WIS": bo_wis},
            "inventory": ["ring"]
        }
    ])
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_uses_lit_ten_and_not_a_die() {
    let doc = book("take10", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let steps = &by_id(&doc["procedures"], "take10")["steps"];
    assert_eq!(
        steps[0],
        json!({"op": "set", "name": "natural", "type": "number", "value": {"lit": 10}})
    );
    assert!(!list(steps.rows().iter().map(|step| &step["op"])).has("roll"));
    assert_eq!(steps[1]["op"], "set");
    assert_eq!(steps[1]["value"]["of"][0], json!({"ref": "natural"}));
    assert_eq!(
        steps[1]["value"]["of"][1],
        json!({"ref": "resource.modifier"})
    );
    assert_eq!(steps[2]["op"], "compare");
    assert_eq!(steps[2]["right"], json!({"ref": "value.target"}));
    let grant = steps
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
        "id": "d20-take10",
        "name": "Take 10",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "take10");
    assert_eq!(stored["steps"][0]["value"], json!({"lit": 10}));
    assert_eq!(
        stored["steps"][1]["value"]["of"][1],
        json!({"ref": "resource.modifier"})
    );
}

#[test]
fn one_under_leaves_the_mark_and_a_tie_marks_the_pass() {
    let over = run(
        &book("take10", json!({"target": 15})),
        "take10",
        json!({}),
        json!({"actor": "ada"}),
    );
    // Document initial modifier is 0, so 10 vs 15 misses.
    assert_eq!(over["outputs"]["total"], 10);
    assert_eq!(over["outputs"]["success"], false);
    assert_eq!(over["outputs"]["mark"], 0);
    assert_eq!(*kept_by(&over, "ada", "modifier"), 0);
    assert_eq!(*kept_by(&over, "ada", "hp"), 10);
    assert_eq!(*kept_by(&over, "ada", "mark"), 0);

    let mut runner = Runner::new(&book("take10", json!({"target": 15})), json!({}));
    runner.hold("ada", "modifier", json!(ADA_WIS));
    let missed = runner.start("take10", json!({}), "ada");
    assert_eq!(missed["outputs"]["total"], 14);
    assert!(missed["outputs"].off("success"));
    assert_eq!(missed["outputs"]["mark"], 0);
    assert_eq!(*kept_by(&missed, "ada", "hp"), 10);
    assert_eq!(*kept_by(&missed, "ada", "modifier"), ADA_WIS);

    runner = Runner::new(&book("take10", json!({"target": 15})), json!({}));
    runner.hold("bo", "modifier", json!(BO_WIS));
    let tied = runner.start("take10", json!({}), "bo");
    assert_eq!(tied["outputs"]["total"], 15);
    assert!(tied["outputs"].on("success"));
    assert_eq!(tied["outputs"]["mark"], 1);
    assert_eq!(*kept_by(&tied, "bo", "hp"), 10);
    assert_eq!(*kept_by(&tied, "bo", "modifier"), BO_WIS);
}

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book("take10", json!({"target": TARGET}));
    shelf.save(json!({
        "id": "d20-take10",
        "name": "Take 10",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Hall",
        "ruleset": "d20-take10",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party(ADA_WIS, BO_WIS, ADA_STR, BO_STR)
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_uses_one_seats_modifier_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "take10-rust");
    let offer = engine.offer("ada", "take10");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "modifier"), ADA_WIS);
    assert_eq!(engine.value("bo", "modifier"), BO_WIS);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 9);

    engine.roll_with(Dice::Seed(7));
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "take10",
            json!({"target": "ada", "command_id": "take10-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "modifier"), BO_WIS);

    let missed = engine.act("ada", "take10", json!({"command_id": "take10-miss"}));
    assert!(missed.off("hit"));
    assert!(missed.at("roll").is_null());
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "modifier"), ADA_WIS);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "modifier"), BO_WIS);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["abilities"]["WIS"], BO_WIS);
    assert_eq!(engine.sheet("ada")["abilities"]["STR"], ADA_STR);

    let tied = engine.act("bo", "take10", json!({"command_id": "take10-tie"}));
    assert!(tied.on("hit"));
    assert!(tied.at("roll").is_null());
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("bo", "modifier"), BO_WIS);
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.value("ada", "modifier"), ADA_WIS);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["abilities"]["STR"], BO_STR);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 0);
    assert_eq!(restored.value("ada", "modifier"), ADA_WIS);
    assert_eq!(restored.value("bo", "mark"), 1);
    assert_eq!(restored.value("bo", "modifier"), BO_WIS);
    assert_eq!(restored.value("ada", "hp"), 10);
}
