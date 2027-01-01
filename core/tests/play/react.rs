//! Spend a pool point and roll against a blow that is already on the table.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Meeting the standing face applies that reaction's defence, and the blow would
//! miss. An unaffordable cost spends nothing. No pending blow is refused.
//! Dicebound stays a Python builtin.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

fn pool(engine: &Table, actor: &str) -> Value {
    holding(engine, "pool", actor)
}

fn blow(engine: &Table, actor: &str) -> Value {
    holding(engine, "blows", actor).or(json!({}))["incoming"].clone()
}

fn faces(engine: &Table, actor: &str) -> Value {
    let die = by_id(&holding(engine, "dice", actor), "iron").clone();
    die["faces"].clone()
}

fn open(shelf: &Shelf, campaign: &str, doc: &Value) -> Table {
    let doc = if doc.is_null() {
        book("react", json!({}))
    } else {
        doc.clone()
    };
    shelf.save(json!({
        "id": "react",
        "name": "React",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Slipway",
        "ruleset": "react",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}]
    });
    shelf.table(&scene, campaign, 7, Dice::Seed(7))
}

#[test]
fn the_compiler_reacts_to_the_blow_and_the_pin_keeps_a_branch() {
    let shelf = &Shelf::new();
    let doc = book("react", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let mut profile = json!({
        "id": "react",
        "name": "React",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut imported = call("import_checks", json!([profile]));
    let steps = by_id(&imported["draft"]["rules"]["procedures"], "react")["steps"].clone();
    assert_eq!(
        steps[0]["effect"],
        json!({
            "op": "react",
            "die": "actor.die.iron",
            "blow": "incoming",
            "attribute": "Brawn",
            "cost": 1,
            "defence": 2
        })
    );
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let mut branched = book("react", json!({}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [
                {
                    "op": "react",
                    "blow": "incoming",
                    "attribute": "Brawn",
                    "cost": 1,
                    "defence": 2
                }
            ]
        }
    ]);
    profile["procedures"] = branched.clone();
    imported = call("import_checks", json!([profile]));
    assert_eq!(imported["scope"], "procedure_document");
    assert_eq!(diagnose(&branched), json!([]));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"],
        "react"
    );
    let engine = open(shelf, "react-branched", &branched);
    let met = engine.act("ada", "react", json!({"command_id": "react-branched"}));
    assert_eq!(met["outcome"]["id"], "resolved");
    assert_eq!(pool(&engine, "ada"), json!({}));
    assert_eq!(blow(&engine, "ada")["defence"], 2);
    assert!(blow(&engine, "ada").off("would_hit"));
    assert_eq!(pool(&engine, "bo"), json!({"Brawn": 1}));
}

#[test]
fn the_pin_keeps_a_branch_that_takes_its_first_arm() {
    let shelf = &Shelf::new();
    let doc = book("react", json!({}));
    let mut profile = json!({
        "id": "react",
        "name": "React",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut branched = book("react", json!({}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"lit": true, "type": "boolean"},
            "then": [
                {
                    "op": "react",
                    "blow": "incoming",
                    "attribute": "Brawn",
                    "cost": 1,
                    "defence": 2
                }
            ]
        }
    ]);
    profile["procedures"] = branched.clone();
    let imported = call("import_checks", json!([profile]));
    assert_eq!(imported["scope"], "procedure_document");
    assert_eq!(diagnose(&branched), json!([]));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"],
        "react"
    );
    let engine = open(shelf, "react-branched", &branched);
    let met = engine.act("ada", "react", json!({"command_id": "react-branched"}));
    assert_eq!(met["outcome"]["id"], "resolved");
    assert_eq!(pool(&engine, "ada"), json!({}));
    assert_eq!(blow(&engine, "ada")["defence"], 2);
    assert!(blow(&engine, "ada").off("would_hit"));
    assert_eq!(pool(&engine, "bo"), json!({"Brawn": 1}));
}

#[test]
fn the_selected_reaction_die_controls_the_draw_regardless_of_order() {
    let shelf = &Shelf::new();
    for index in [0, 1] {
        let mut doc = book("react", json!({}));
        doc["dice"].insert(
            index as usize,
            json!({"id": "glass", "cap": 1, "faces": list((0..8).map(|_| json!({})))}),
        );
        doc["procedures"][0]["steps"][0]["die"] = json!("glass");
        let engine = open(shelf, &format!("reaction-glass-{index}"), &doc);
        engine.roll_with(Dice::Faces(vec![]));
        assert!(engine.offer("ada", "react").off("blocked"));
        engine.act("ada", "react", json!({"command_id": "glass"}));
        // The table held the ten that was set out to an eight-sided die.
        assert_eq!(list(engine.thrown().rows().iter()), json!([8]));
        assert_eq!(pool(&engine, "ada"), json!({}));
        assert_eq!(pool(&engine, "bo"), json!({"Brawn": 1}));
    }
}

#[test]
fn a_new_campaign_meets_the_face_and_leaves_the_other_seat() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "react-rust", &Value::Null);
    let offer = engine.offer("ada", "react");
    assert!(offer.off("blocked"));
    assert_eq!(pool(&engine, "ada"), json!({"Brawn": 1}));
    assert_eq!(pool(&engine, "bo"), json!({"Brawn": 1}));
    assert_eq!(blow(&engine, "ada")["face"], 1);
    assert!(blow(&engine, "ada").on("would_hit"));
    assert_eq!(blow(&engine, "bo")["face"], 1);
    assert!(blow(&engine, "bo").on("would_hit"));
    let held = faces(&engine, "ada");
    assert!(engine.offer("ada", "react_short")["blocked"].has("Brawn x1"));
    assert!(engine.offer("ada", "react_idle")["blocked"].has("You have no incoming attack"));

    let mut before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "react",
            json!({"target": "ada", "command_id": "react-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);

    before = engine.game();
    let short = denied(|| engine.act("ada", "react_short", json!({"command_id": "react-short"})));
    assert!(short.contains("Brawn x1"));
    assert_eq!(engine.game(), before);
    assert_eq!(pool(&engine, "ada"), json!({"Brawn": 1}));
    assert_eq!(pool(&engine, "bo"), json!({"Brawn": 1}));
    assert_eq!(blow(&engine, "ada")["face"], 1);
    assert!(blow(&engine, "ada").on("would_hit"));
    assert_eq!(blow(&engine, "bo")["face"], 1);

    before = engine.game();
    let idle = denied(|| engine.act("ada", "react_idle", json!({"command_id": "react-idle"})));
    assert!(idle.contains("You have no incoming attack"));
    assert_eq!(engine.game(), before);
    assert_eq!(pool(&engine, "ada"), json!({"Brawn": 1}));
    assert_eq!(blow(&engine, "ada")["face"], 1);
    assert!(blow(&engine, "ada").on("would_hit"));
    assert_eq!(pool(&engine, "bo"), json!({"Brawn": 1}));
    assert_eq!(faces(&engine, "ada"), held);

    let met = engine.act("ada", "react", json!({"command_id": "react-once"}));
    assert_eq!(met["outcome"]["id"], "resolved");
    let rolled = engine.thrown().rows().last().unwrap().n();
    assert!(rolled >= blow(&engine, "ada")["face"].n());
    assert_eq!(pool(&engine, "ada"), json!({}));
    assert_eq!(blow(&engine, "ada")["face"], 1);
    assert_eq!(blow(&engine, "ada")["defence"], 2);
    assert!(blow(&engine, "ada").off("would_hit"));
    assert_eq!(pool(&engine, "bo"), json!({"Brawn": 1}));
    assert_eq!(blow(&engine, "bo")["face"], 1);
    assert_eq!(blow(&engine, "bo")["defence"], 0);
    assert!(blow(&engine, "bo").on("would_hit"));
    assert_eq!(faces(&engine, "ada"), held);
    assert_eq!(faces(&engine, "bo"), held);

    engine.replays();

    let restored = engine.reopened_with(Dice::Faces(vec![1]));
    assert_eq!(pool(&restored, "ada"), json!({}));
    assert_eq!(blow(&restored, "ada")["face"], 1);
    assert_eq!(blow(&restored, "ada")["defence"], 2);
    assert!(blow(&restored, "ada").off("would_hit"));
    assert_eq!(pool(&restored, "bo"), json!({"Brawn": 1}));
    assert_eq!(blow(&restored, "bo")["face"], 1);
    assert_eq!(blow(&restored, "bo")["defence"], 0);
    assert!(blow(&restored, "bo").on("would_hit"));
}
