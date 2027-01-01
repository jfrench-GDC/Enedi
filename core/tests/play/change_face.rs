//! Spend a face point to change one die face.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! One point writes a pip on a blank face and that face counts toward proficiency.
//! A face that is already full spends nothing. Dicebound stays a Python builtin.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

fn faces(engine: &Table, actor: &str) -> Value {
    let die = by_id(&holding(engine, "dice", actor), "iron").clone();
    die["faces"].clone()
}

fn open(shelf: &Shelf, campaign: &str, doc: &Value) -> Table {
    let doc = if doc.is_null() {
        book("change_face", json!({}))
    } else {
        doc.clone()
    };
    shelf.save(json!({
        "id": "change-face",
        "name": "Change a face",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Slipway",
        "ruleset": "change-face",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}]
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn symbol_and_resource_have_independent_keys() {
    let shelf = &Shelf::new();
    let mut doc = book("change_face", json!({}));
    let tide = merged(&doc["resources"][1], json!({"id": "tide", "label": "Tide"}));
    doc["resources"].push(tide);
    doc["procedures"][0]["steps"][0]["resource"] = json!("tide");
    let engine = open(shelf, "face-key", &doc);
    engine.act("ada", "change_face", json!({}));
    assert_eq!(engine.value("ada", "tide"), 2);
    assert_eq!(engine.value("ada", "brawn"), 1);
    assert_eq!(engine.value("bo", "tide"), 1);
}

#[test]
fn edit_then_open_combined_face_agrees_in_rehearsal_and_live_after_reload() {
    let shelf = &Shelf::new();
    let mut doc = book("change_face", json!({}));
    doc["dice"][0].update(json!({"cap": 4, "faces": [{"Brawn": 2, "Insight": 1}, {}, {}, {}]}));
    doc["resources"][0]["initial"] = json!(2);
    doc["procedures"][1]["steps"][0]["index"] = json!(0);
    let mut pool = construct(
        "open_pool",
        "Open the pool",
        json!([{"op": "pool"}]),
        json!({}),
    );
    pool["player_action"] = json!(true);
    doc["procedures"].push(&pool);
    let profile = json!({
        "id": "change-face",
        "name": "Change a face",
        "family": "blank",
        "sheet": "written",
        "procedures": doc
    });

    let draft = call("import_checks", json!([profile]))["draft"].clone();
    let original = json!({"Brawn": 2, "Insight": 1});
    let raised = json!({"Brawn": 3, "Insight": 1});
    assert_eq!(
        draft["rules"]["dice"][0]["faces"][0]["value"],
        json!({"pips": original})
    );
    let compiled = call("author", json!([draft]));
    assert_eq!(compiled["diagnostics"], json!([]));
    assert!(compiled["digest"].truthy());
    let case = json!({
        "seed": 7,
        "commands": list([("open_pool", json!([1])), ("change_face", json!([])), ("raise_full", json!([])), ("open_pool", json!([1]))].into_iter().map(|(action, positions)| json!({
            "kind": "play",
            "seat": "actor.seat.player",
            "action": format!("actor.action.{action}"),
            "positions": positions
        })))
    });
    let found = call("rehearse", json!([draft, case]))["receipts"].clone();
    assert!(found[0].on("accepted"), "{}", found[0]);
    assert!(found[1].on("accepted"), "{}", found[1]);
    assert!(found[2].off("accepted"), "{}", found[2]);
    assert!(found[3].on("accepted"), "{}", found[3]);
    assert_eq!(found[0]["state"]["pools"]["actor"], original);
    assert_eq!(found[3]["state"]["pools"]["actor"], raised);
    assert_eq!(found[3]["state"]["balances"]["actor.resource.brawn"], 1);
    assert_eq!(
        found[3]["state"]["balances"]["actor.resource.face_points"],
        1
    );

    let engine = open(shelf, "combined-face", &doc);
    engine.roll_with(Dice::Faces(vec![1]));

    let submit =
        |action: &str, ident: &str| engine.act("ada", action, json!({"command_id": ident}));

    submit("open_pool", "before");
    assert_eq!(holding(&engine, "pool", "ada"), original);
    submit("change_face", "edit");
    assert!(submit("change_face", "edit").on("duplicate"));
    assert!(engine.offer("ada", "raise_full")["blocked"].has("at most 4"));
    assert!(denied(|| submit("raise_full", "refused")).contains("at most 4"));
    engine.reload();
    engine.roll_with(Dice::Faces(vec![1]));
    submit("open_pool", "after");
    assert_eq!(
        holding(&engine, "pool", "ada"),
        found[3]["state"]["pools"]["actor"]
    );
    assert_eq!(engine.value("ada", "brawn"), 1);
    assert_eq!(engine.value("ada", "face_points"), 1);
    assert_eq!(engine.value("bo", "face_points"), 2);
    assert_eq!(faces(&engine, "bo")[0], original);
    assert!(!engine.session()["pool"].has("bo"));
}

#[test]
fn compiler_rejects_multi_pip_faces_past_the_cap() {
    let mut doc = book("change_face", json!({}));
    doc["dice"][0].update(json!({"cap": 2, "faces": [{"Brawn": 2, "Insight": 1}, {}, {}, {}]}));
    let profile = json!({
        "id": "change-face",
        "name": "Change a face",
        "family": "blank",
        "sheet": "written",
        "procedures": doc
    });
    assert!(matches(
        "/dice/0/faces/0: .*2 points",
        &denied(|| call("import_checks", json!([profile])))
    ));
}

#[test]
fn the_compiler_writes_the_blank_face_and_the_pin_keeps_a_branch() {
    let shelf = &Shelf::new();
    let doc = book("change_face", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let mut profile = json!({
        "id": "change-face",
        "name": "Change a face",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut imported = call("import_checks", json!([profile]));
    let steps = by_id(&imported["draft"]["rules"]["procedures"], "change_face")["steps"].clone();
    assert_eq!(
        steps[0]["effect"],
        json!({
            "op": "face",
            "die": "actor.die.iron",
            "index": 0,
            "attribute": "Brawn",
            "cap": 1,
            "account": "actor.resource.brawn"
        })
    );
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "change_face");
    assert_eq!(stored["steps"][0]["op"], "face");
    assert_eq!(stored["steps"][0]["die"], "iron");
    let mut branched = book("change_face", json!({}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [
                {
                    "op": "face",
                    "resource": "brawn",
                    "die": "iron",
                    "index": 0,
                    "attribute": "Brawn"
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
        "face"
    );
    let engine = open(shelf, "face-branched", &branched);
    let changed = engine.act("ada", "change_face", json!({"command_id": "face-branched"}));
    assert_eq!(changed["outcome"]["id"], "resolved");
    assert_eq!(faces(&engine, "ada")[0], json!({"Brawn": 1}));
    assert_eq!(faces(&engine, "bo")[0], json!({}));
}

#[test]
fn the_pin_keeps_a_branch_that_takes_its_first_arm() {
    let shelf = &Shelf::new();
    let doc = book("change_face", json!({}));
    let mut profile = json!({
        "id": "change-face",
        "name": "Change a face",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut branched = book("change_face", json!({}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"lit": true, "type": "boolean"},
            "then": [
                {
                    "op": "face",
                    "resource": "brawn",
                    "die": "iron",
                    "index": 0,
                    "attribute": "Brawn"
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
        "face"
    );
    let engine = open(shelf, "face-branched", &branched);
    let changed = engine.act("ada", "change_face", json!({"command_id": "face-branched"}));
    assert_eq!(changed["outcome"]["id"], "resolved");
    assert_eq!(faces(&engine, "ada")[0], json!({"Brawn": 1}));
    assert_eq!(faces(&engine, "bo")[0], json!({}));
}

#[test]
fn a_new_campaign_changes_one_face_and_leaves_the_other_seat() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "face-rust", &Value::Null);
    let offer = engine.offer("ada", "change_face");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "face_points"), 1);
    assert_eq!(engine.value("bo", "face_points"), 1);
    assert_eq!(engine.value("ada", "brawn"), 1);
    assert_eq!(engine.value("bo", "brawn"), 1);
    assert_eq!(faces(&engine, "ada")[0], json!({}));
    assert_eq!(faces(&engine, "bo")[0], json!({}));
    assert!(engine.offer("ada", "raise_full")["blocked"].has("at most 1"));

    let mut before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "change_face",
            json!({"target": "ada", "command_id": "face-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);

    let full = denied(|| engine.act("ada", "raise_full", json!({"command_id": "face-full"})));
    assert!(full.contains("at most 1"));
    assert_eq!(engine.value("ada", "face_points"), 1);
    assert_eq!(engine.value("ada", "brawn"), 1);
    assert_eq!(faces(&engine, "ada")[1], json!({"Brawn": 1}));
    assert_eq!(faces(&engine, "bo")[0], json!({}));

    let changed = engine.act("ada", "change_face", json!({"command_id": "face-once"}));
    assert_eq!(changed["outcome"]["id"], "resolved");
    assert_eq!(faces(&engine, "ada")[0], json!({"Brawn": 1}));
    assert_eq!(faces(&engine, "ada")[1], json!({"Brawn": 1}));
    assert_eq!(engine.value("ada", "face_points"), 0);
    assert_eq!(engine.value("ada", "brawn"), 2);
    assert_eq!(faces(&engine, "bo")[0], json!({}));
    assert_eq!(faces(&engine, "bo")[1], json!({"Brawn": 1}));
    assert_eq!(engine.value("bo", "face_points"), 1);
    assert_eq!(engine.value("bo", "brawn"), 1);
    assert_eq!(
        engine.offer("ada", "change_face")["blocked"],
        "Requirement not met"
    );

    before = engine.game();
    let refused = denied(|| engine.act("ada", "change_face", json!({"command_id": "face-again"})));
    assert!(refused.contains("Requirement not met"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.value("ada", "brawn"), 2);
    assert_eq!(faces(&engine, "bo")[0], json!({}));

    engine.replays();

    let restored = engine.reopened_with(Dice::Faces(vec![]));
    assert_eq!(faces(&restored, "ada")[0], json!({"Brawn": 1}));
    assert_eq!(restored.value("ada", "face_points"), 0);
    assert_eq!(restored.value("ada", "brawn"), 2);
    assert_eq!(faces(&restored, "bo")[0], json!({}));
    assert_eq!(restored.value("bo", "brawn"), 1);
}
