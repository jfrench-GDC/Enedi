//! Roll 2d6 and succeed when any face meets the Tiny success number.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Any face at or over 5 succeeds. Focus succeeds on 4+. Traits are fiction
//! tags and are not read as a rating. A miss leaves hit points and the other
//! seat alone. Tiny stays a Python builtin.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

// Seed 7's first two 2d6 pairs are 3 then 2, and 4 then 6.
// 3 and 2 miss a test. 4 and 6 succeed. Focus would pass on that first 4.
const ADA_HP: i64 = 6;
const BO_HP: i64 = 8;

fn ada_traits() -> Value {
    json!(["Brave", "Quick"])
}

fn bo_traits() -> Value {
    json!(["Keen"])
}

fn party() -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": ADA_HP,
            "max_hp": ADA_HP,
            "heritage": "Human",
            "traits": ada_traits(),
            "weapon_group": "light melee"
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": BO_HP,
            "max_hp": BO_HP,
            "heritage": "Fey",
            "traits": bo_traits(),
            "weapon_group": "ranged"
        }
    ])
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_reuses_roll_sum_and_the_highest_face() {
    let doc = book("tiny_test", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let test = by_id(&doc["procedures"], "test");
    let focus = by_id(&doc["procedures"], "focus");
    assert_eq!(
        test["steps"][0],
        json!({"op": "roll", "as": "die", "count": {"lit": 2}, "sides": 6, "mode": "sum"})
    );
    assert_eq!(
        test["steps"][1]["value"],
        json!({"read": "die", "reading": "highest"})
    );
    assert_eq!(test["steps"][2]["right"], json!({"lit": 5}));
    assert_eq!(focus["steps"][2]["right"], json!({"lit": 4}));
    let grant = test["steps"]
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
        "id": "tiny-test",
        "name": "Tiny test",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "test");
    assert_eq!(stored["steps"][0]["mode"], "sum");
    assert_eq!(stored["steps"][0]["count"], json!({"lit": 2}));
    assert_eq!(stored["steps"][0]["sides"], 6);
    assert_eq!(stored["steps"][1]["value"]["reading"], "highest");

    let missed = run(
        &doc,
        "test",
        json!({}),
        json!({"force": {"die": [4, 2]}, "actor": "ada"}),
    );
    assert_eq!(missed["outputs"]["total"], 4);
    assert!(missed["outputs"].off("success"));
    assert_eq!(missed["outputs"]["mark"], 0);
    let made = run(
        &doc,
        "test",
        json!({}),
        json!({"force": {"die": [5, 1]}, "actor": "ada"}),
    );
    assert_eq!(made["outputs"]["total"], 5);
    assert!(made["outputs"].on("success"));
    assert_eq!(made["outputs"]["mark"], 1);
    let focused = run(
        &doc,
        "focus",
        json!({}),
        json!({"force": {"die": [4, 2]}, "actor": "ada"}),
    );
    assert_eq!(focused["outputs"]["total"], 4);
    assert!(focused["outputs"].on("success"));
    assert_eq!(focused["outputs"]["mark"], 1);
    let low = run(
        &doc,
        "focus",
        json!({}),
        json!({"force": {"die": [3, 2]}, "actor": "ada"}),
    );
    assert_eq!(low["outputs"]["total"], 3);
    assert!(low["outputs"].off("success"));
    assert_eq!(low["outputs"]["mark"], 0);
}

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book("tiny_test", json!({}));
    shelf.save(json!({
        "id": "tiny-test",
        "name": "Tiny test",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Corridor",
        "ruleset": "tiny-test",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party()
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_marks_a_pass_and_leaves_the_other_seat() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "tiny-rust");
    let offer = engine.offer("ada", "test");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert!(engine.offer("ada", "focus").off("blocked"));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), ADA_HP);
    assert_eq!(engine.value("bo", "hp"), ADA_HP);
    assert_eq!(engine.sheet("ada")["hp"], ADA_HP);
    assert_eq!(engine.sheet("bo")["hp"], BO_HP);
    assert_eq!(engine.sheet("ada")["traits"], ada_traits());
    assert_eq!(engine.sheet("bo")["traits"], bo_traits());

    // Seed 7's first two d6s are 3 then 2. Both miss a test.
    engine.roll_with(Dice::Seed(7));
    let missed = engine.act("ada", "test", json!({"command_id": "test-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(missed["roll"], 5);
    assert_eq!(engine.thrown(), json!([3, 2]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), ADA_HP);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), ADA_HP);
    assert_eq!(engine.sheet("ada")["traits"], ada_traits());
    assert_eq!(engine.sheet("bo")["traits"], bo_traits());
    assert_eq!(engine.sheet("bo")["hp"], BO_HP);

    let rolled = engine.thrown();
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "test",
            json!({"target": "ada", "command_id": "test-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), rolled);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);

    // The next pair is 4 then 6. Focus succeeds on that 4.
    let focused = engine.act("bo", "focus", json!({"command_id": "focus-hit"}));
    assert!(focused.on("hit"));
    assert_eq!(focused["roll"], 10);
    assert_eq!(engine.thrown(), json!([3, 2, 4, 6]));
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(engine.value("bo", "hp"), ADA_HP);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), ADA_HP);
    assert_eq!(engine.sheet("ada")["hp"], ADA_HP);
    assert_eq!(engine.sheet("bo")["hp"], BO_HP);
    assert_eq!(engine.sheet("bo")["traits"], bo_traits());
    assert_eq!(engine.sheet("ada")["heritage"], "Human");

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 0);
    assert_eq!(restored.value("bo", "mark"), 1);
    assert_eq!(restored.value("ada", "hp"), ADA_HP);
    assert_eq!(restored.value("bo", "hp"), ADA_HP);
    assert_eq!(restored.sheet("bo")["hp"], BO_HP);
}
