//! Roll the dice into one seat's pool.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! The shown faces replace the pool. A blank face adds nothing, and the dice
//! themselves stay. Opening an enemy blow stays on the catalog engine.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

fn pool(engine: &Table, actor: &str) -> Value {
    holding(engine, "pool", actor)
}

fn faces_of(engine: &Table, actor: &str) -> Value {
    let die = by_id(&holding(engine, "dice", actor), "iron").clone();
    die["faces"].clone()
}

fn open(shelf: &Shelf, campaign: &str, doc: &Value) -> Table {
    let doc = if doc.is_null() {
        book("open_pool", json!({}))
    } else {
        doc.clone()
    };
    shelf.save(json!({
        "id": "open-pool",
        "name": "Open the pool",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Slipway",
        "ruleset": "open-pool",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}]
    });
    shelf.table(&scene, campaign, 7, Dice::Seed(7))
}

#[test]
fn the_compiler_opens_the_pool_and_the_pin_keeps_a_branch() {
    let shelf = &Shelf::new();
    let doc = book("open_pool", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let mut profile = json!({
        "id": "open-pool",
        "name": "Open the pool",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut imported = call("import_checks", json!([profile]));
    let steps = by_id(&imported["draft"]["rules"]["procedures"], "open_pool")["steps"].clone();
    assert_eq!(steps[0]["effect"], json!({"op": "pool"}));
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let mut branched = book("open_pool", json!({}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [{"op": "pool"}]
        }
    ]);
    profile["procedures"] = branched.clone();
    imported = call("import_checks", json!([profile]));
    assert_eq!(imported["scope"], "procedure_document");
    assert_eq!(diagnose(&branched), json!([]));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"],
        "pool"
    );
    let engine = open(shelf, "pool-branched", &branched);
    let opened = engine.act("ada", "open_pool", json!({"command_id": "pool-branched"}));
    assert_eq!(opened["outcome"]["id"], "resolved");
    let faces = json!([{"Brawn": 1}, {}, {"Finesse": 1}, {"Insight": 1}]);
    let first = &faces[(engine.thrown().rows().last().unwrap().n() - 1) as usize];
    assert_eq!(pool(&engine, "ada"), *first);
    assert!(pool(&engine, "bo").is_null());
}

#[test]
fn the_pin_keeps_a_branch_that_takes_its_first_arm() {
    let shelf = &Shelf::new();
    let doc = book("open_pool", json!({}));
    let mut profile = json!({
        "id": "open-pool",
        "name": "Open the pool",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut branched = book("open_pool", json!({}));
    branched["procedures"][0]["steps"] = json!([
        {"op": "branch", "when": {"lit": true, "type": "boolean"}, "then": [{"op": "pool"}]}
    ]);
    profile["procedures"] = branched.clone();
    let imported = call("import_checks", json!([profile]));
    assert_eq!(imported["scope"], "procedure_document");
    assert_eq!(diagnose(&branched), json!([]));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"],
        "pool"
    );
    let engine = open(shelf, "pool-branched", &branched);
    let opened = engine.act("ada", "open_pool", json!({"command_id": "pool-branched"}));
    assert_eq!(opened["outcome"]["id"], "resolved");
    let faces = json!([{"Brawn": 1}, {}, {"Finesse": 1}, {"Insight": 1}]);
    let first = &faces[(engine.thrown().rows().last().unwrap().n() - 1) as usize];
    assert_eq!(pool(&engine, "ada"), *first);
    assert!(pool(&engine, "bo").is_null());
}

#[test]
fn a_new_campaign_replaces_one_pool_and_leaves_the_other_seat() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "pool-rust", &Value::Null);
    let offer = engine.offer("ada", "open_pool");
    assert!(offer.off("blocked"));
    assert!(pool(&engine, "ada").is_null());
    assert!(pool(&engine, "bo").is_null());
    let held = faces_of(&engine, "ada");
    let faces = json!([{"Brawn": 1}, {}, {"Finesse": 1}, {"Insight": 1}]);

    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "open_pool",
            json!({"target": "ada", "command_id": "pool-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);

    engine.roll_with(Dice::Faces(vec![3]));
    let opened = engine.act("ada", "open_pool", json!({"command_id": "pool-once"}));
    assert_eq!(opened["outcome"]["id"], "resolved");
    let first = &faces[(engine.thrown().rows().last().unwrap().n() - 1) as usize];
    assert_eq!(pool(&engine, "ada"), *first);
    assert_ne!(*first, faces[1]);
    assert!(pool(&engine, "bo").is_null());
    assert_eq!(faces_of(&engine, "ada"), held);
    assert_eq!(faces_of(&engine, "bo"), held);

    let blank = engine.act("ada", "open_pool", json!({"command_id": "pool-blank"}));
    assert_eq!(blank["outcome"]["id"], "resolved");
    let second = &faces[(engine.thrown().rows().last().unwrap().n() - 1) as usize];
    assert_ne!(second, first);
    assert_eq!(pool(&engine, "ada"), *second);
    assert!(pool(&engine, "bo").is_null());
    assert_eq!(faces_of(&engine, "ada"), held);

    engine.replays();

    let restored = engine.reopened_with(Dice::Faces(vec![1]));
    assert_eq!(pool(&restored, "ada"), *second);
    assert!(pool(&restored, "bo").is_null());
    assert_eq!(faces_of(&restored, "ada"), held);
}
