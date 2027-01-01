//! Ready an item from the pack into a hand.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Equipping holds the item at once and makes it active one round later. The
//! lantern is the dock's own tool. Dicebound stays a Python builtin.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

fn zones(engine: &Table) -> Value {
    engine.session()["zones"].or(json!({}))
}

fn open(shelf: &Shelf, campaign: &str, doc: &Value) -> Table {
    let doc = if doc.is_null() {
        book("equip", json!({}))
    } else {
        doc.clone()
    };
    shelf.save(json!({
        "id": "ready-lantern",
        "name": "Equip",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Slipway",
        "ruleset": "ready-lantern",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}]
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn the_compiler_moves_the_placed_lantern_and_the_pin_keeps_a_branch() {
    let shelf = &Shelf::new();
    let doc = book("equip", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let mut profile = json!({
        "id": "ready-lantern",
        "name": "Equip",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut imported = call("import_checks", json!([profile]));
    let steps = by_id(&imported["draft"]["rules"]["procedures"], "equip")["steps"].clone();
    assert_eq!(
        steps[0]["effect"],
        json!({
            "op": "move",
            "card": "lantern",
            "from": "actor.zone.pack",
            "to": "actor.zone.hand"
        })
    );
    assert_eq!(steps[1]["effect"]["account"], "actor.resource.delay");
    assert_eq!(steps[1]["effect"]["delta"], json!({"literal": 1}));
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = &host["plan"]["document"]["procedures"][0];
    assert_eq!(stored["steps"][0]["op"], "move");
    assert_eq!(stored["steps"][0]["card"], "lantern");
    assert_eq!(stored["steps"][1]["resource"], "delay");
    let mut branched = book("equip", json!({}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [{"op": "move", "card": "lantern", "from": "pack", "to": "hand"}]
        }
    ]);
    profile["procedures"] = branched.clone();
    imported = call("import_checks", json!([profile]));
    assert_eq!(imported["scope"], "procedure_document");
    assert_eq!(diagnose(&branched), json!([]));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"],
        "move"
    );
    let engine = open(shelf, "equip-branched", &branched);
    let held = engine.act("ada", "equip", json!({"command_id": "equip-branched"}));
    assert_eq!(held["outcome"]["id"], "resolved");
    assert_eq!(zones(&engine)["hand"], json!(["lantern"]));
    assert_eq!(zones(&engine)["pack"], json!([]));
}

#[test]
fn the_pin_keeps_a_branch_that_takes_its_first_arm() {
    let shelf = &Shelf::new();
    let doc = book("equip", json!({}));
    let mut profile = json!({
        "id": "ready-lantern",
        "name": "Equip",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut branched = book("equip", json!({}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"lit": true, "type": "boolean"},
            "then": [{"op": "move", "card": "lantern", "from": "pack", "to": "hand"}]
        }
    ]);
    profile["procedures"] = branched.clone();
    let imported = call("import_checks", json!([profile]));
    assert_eq!(imported["scope"], "procedure_document");
    assert_eq!(diagnose(&branched), json!([]));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"],
        "move"
    );
    let engine = open(shelf, "equip-branched", &branched);
    let held = engine.act("ada", "equip", json!({"command_id": "equip-branched"}));
    assert_eq!(held["outcome"]["id"], "resolved");
    assert_eq!(zones(&engine)["hand"], json!(["lantern"]));
    assert_eq!(zones(&engine)["pack"], json!([]));
}

#[test]
fn a_new_campaign_readies_the_lantern_and_a_second_equip_moves_nothing() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "equip-rust", &Value::Null);
    let offer = engine.offer("ada", "equip");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "delay"), 0);
    assert_eq!(engine.value("bo", "delay"), 0);
    let counts = object(
        engine.panel("ada")["zones"]
            .rows()
            .iter()
            .map(|row| (text(&row["id"]), row["count"].clone())),
    );
    assert_eq!(counts["pack"], 1);
    assert_eq!(counts["hand"], 0);

    let mut before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "equip",
            json!({"target": "ada", "command_id": "equip-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.value("bo", "delay"), 0);
    assert_eq!(engine.value("ada", "delay"), 0);

    let held = engine.act("ada", "equip", json!({"command_id": "equip-once"}));
    assert_eq!(held["outcome"]["id"], "resolved");
    assert_eq!(zones(&engine)["hand"], json!(["lantern"]));
    assert_eq!(zones(&engine)["pack"], json!([]));
    assert_eq!(engine.value("ada", "delay"), 1);
    assert_eq!(engine.value("bo", "delay"), 0);
    assert_eq!(
        engine.offer("ada", "equip")["blocked"],
        "Requirement not met"
    );
    assert_eq!(
        engine.offer("bo", "equip")["blocked"],
        "Check the action bindings in Studio"
    );
    let other = denied(|| engine.act("bo", "equip", json!({"command_id": "equip-bo"})));
    assert!(other.contains("Check the action bindings"));
    assert_eq!(engine.value("bo", "delay"), 0);
    assert_eq!(zones(&engine)["hand"], json!(["lantern"]));

    before = engine.game();
    let refused = denied(|| engine.act("ada", "equip", json!({"command_id": "equip-again"})));
    assert!(refused.contains("Requirement not met"));
    assert_eq!(engine.game(), before);
    assert_eq!(zones(&engine)["hand"], json!(["lantern"]));
    assert_eq!(engine.value("ada", "delay"), 1);
    assert_eq!(engine.value("bo", "delay"), 0);

    engine.replays();

    let restored = engine.reopened_with(Dice::Faces(vec![]));
    assert_eq!(zones(&restored)["hand"], json!(["lantern"]));
    assert_eq!(zones(&restored)["pack"], json!([]));
    assert_eq!(restored.value("ada", "delay"), 1);
    assert_eq!(restored.value("bo", "delay"), 0);
    assert_eq!(
        restored.offer("ada", "equip")["blocked"],
        "Requirement not met"
    );
}
