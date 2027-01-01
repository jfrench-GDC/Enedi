//! Spend one fate point to add +2 to a 4dF roll.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Four d3 faces lose two each, so 3 reads as +1 and 2 as 0. A tie meets the
//! target. A missing point spends nothing and does not add +2. The other seat's
//! points stay put. Fate and Contextbound stay Python builtins.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

// Seed 7's first three 4dF rolls. Each face minus 2 is the Fudge face.
// Ada's Fight is 2 and the target is 4, so the first roll ties only with +2.
// The second roll is taken with no point left, so +2 is not added.
fn seed_faces() -> Value {
    json!([[2, 1, 2, 3], [1, 1, 3, 1], [2, 3, 1, 3]])
}
const TARGET: i64 = 4;
const ADA_FIGHT: i64 = 2;
const BO_FIGHT: i64 = 4;
const ADA_FATE: i64 = 1;
const BO_FATE: i64 = 3;
const ADA_ASPECT: &str = "Quick";
const BO_ASPECT: &str = "Steady";

fn fudge(faces: &Value) -> i64 {
    faces.rows().iter().map(|face| face.n()).sum::<i64>() - 8
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_maps_four_d3_faces_and_a_branch_only_adds_plus_two() {
    let doc = book(
        "fate_invoke",
        json!({"target": TARGET, "skill": ADA_FIGHT, "fate": ADA_FATE}),
    );
    assert_eq!(diagnose(&doc), json!([]));
    let invoke = by_id(&doc["procedures"], "invoke");
    assert_eq!(invoke["steps"][0]["op"], "roll");
    assert_eq!(invoke["steps"][0]["count"], json!({"lit": 4}));
    assert_eq!(invoke["steps"][0]["sides"], 3);
    assert!(!invoke["steps"][0].has("instrument"));
    assert_eq!(
        set(invoke["steps"].rows().iter().map(|step| &step["op"])),
        set(["roll", "set", "branch", "compare", "adjust", "commit"])
    );
    let spend = invoke["steps"]
        .rows()
        .iter()
        .find(|step| step["op"] == "branch" && step["when"] == json!({"ref": "holding"}))
        .unwrap()
        .clone();
    assert!(!spend.has("else"));
    assert_eq!(
        list(spend["then"].rows().iter().map(|step| &step["op"])),
        json!(["adjust", "set"])
    );
    assert_eq!(spend["then"][0]["amount"], json!({"lit": -1}));
    assert_eq!(spend["then"][1]["value"], json!({"lit": 2}));
    assert_eq!(
        invoke["steps"]
            .rows()
            .iter()
            .find(|step| step["name"] == "bonus")
            .unwrap()["value"],
        json!({"lit": 0})
    );
    let profile = json!({
        "id": "fate-invoke",
        "name": "Fate invoke",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "invoke");
    assert_eq!(stored["steps"][0]["op"], "roll");
    assert_eq!(stored["steps"][0]["sides"], 3);
}

#[test]
fn a_tie_spends_and_a_missing_point_adds_nothing() {
    let held = book(
        "fate_invoke",
        json!({"target": TARGET, "skill": ADA_FIGHT, "fate": ADA_FATE}),
    );
    let tied = run(
        &held,
        "invoke",
        json!({}),
        json!({"force": {"dice": [2, 2, 2, 2]}, "actor": "ada"}),
    );
    assert_eq!(tied["outputs"]["natural"], 0);
    assert_eq!(tied["outputs"]["bonus"], 2);
    assert_eq!(tied["outputs"]["total"], TARGET);
    assert!(tied["outputs"].on("success"));
    assert_eq!(tied["outputs"]["fate"], 0);
    assert_eq!(tied["outputs"]["mark"], 1);

    let short = run(
        &held,
        "invoke",
        json!({}),
        json!({"force": {"dice": [1, 2, 2, 2]}, "actor": "ada"}),
    );
    assert_eq!(short["outputs"]["natural"], -1);
    assert_eq!(short["outputs"]["bonus"], 2);
    assert_eq!(short["outputs"]["total"], TARGET - 1);
    assert!(short["outputs"].off("success"));
    assert_eq!(short["outputs"]["fate"], 0);
    assert_eq!(short["outputs"]["mark"], 0);

    // The same 0 would tie if +2 were added. It misses, and the point stays.
    let empty = book(
        "fate_invoke",
        json!({"target": TARGET, "skill": ADA_FIGHT, "fate": 0}),
    );
    let missed = run(
        &empty,
        "invoke",
        json!({}),
        json!({"force": {"dice": [2, 2, 2, 2]}, "actor": "ada"}),
    );
    assert_eq!(missed["outputs"]["natural"], 0);
    assert_eq!(missed["outputs"]["bonus"], 0);
    assert_eq!(missed["outputs"]["total"], ADA_FIGHT);
    assert!(missed["outputs"].off("success"));
    assert_eq!(missed["outputs"]["fate"], 0);
    assert_eq!(missed["outputs"]["mark"], 0);

    let mapped = run(
        &empty,
        "invoke",
        json!({}),
        json!({"force": {"dice": [3, 2, 1, 2]}, "actor": "ada"}),
    );
    assert_eq!(mapped["outputs"]["natural"], fudge(&json!([3, 2, 1, 2])));
    assert_eq!(mapped["outputs"]["natural"], 0);
    assert_eq!(mapped["outputs"]["bonus"], 0);
}

fn sheet(engine: &Table, actor: &str) -> Value {
    engine.sheet(actor)
}

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book(
        "fate_invoke",
        json!({"target": TARGET, "skill": 0, "fate": 0}),
    );
    shelf.save(json!({
        "id": "fate-invoke",
        "name": "Fate invoke",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Crossing",
        "ruleset": "fate-invoke",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [
            {
                "id": "ada",
                "name": "Ada",
                "hp": 10,
                "fate_points": ADA_FATE,
                "skills": {"Fight": ADA_FIGHT},
                "aspects": [ADA_ASPECT],
                "physical_stress": [1, 2]
            },
            {
                "id": "bo",
                "name": "Bo",
                "hp": 10,
                "fate_points": BO_FATE,
                "skills": {"Fight": BO_FIGHT},
                "aspects": [BO_ASPECT],
                "physical_stress": [1, 2]
            }
        ]
    });
    shelf.table(&scene, campaign, 7, Dice::Seed(7))
}

#[test]
fn a_new_campaign_spends_one_point_for_plus_two_and_leaves_the_other_seat() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "fate-rust");
    let offer = engine.offer("ada", "invoke");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "fate"), ADA_FATE);
    assert_eq!(engine.value("bo", "fate"), BO_FATE);
    assert_eq!(engine.value("ada", "fight"), ADA_FIGHT);
    assert_eq!(engine.value("bo", "fight"), BO_FIGHT);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "shown"), 0);
    assert_eq!(sheet(&engine, "ada")["aspects"], json!([ADA_ASPECT]));
    assert_eq!(sheet(&engine, "bo")["physical_stress"], json!([1, 2]));

    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "invoke",
            json!({"target": "ada", "command_id": "invoke-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));

    // 2, 1, 2, 3 is fudge 0. Fight 2 and +2 tie the target of 4.
    let tied = engine.act("ada", "invoke", json!({"command_id": "invoke-tie"}));
    assert!(tied.on("hit"));
    assert_eq!(list(engine.thrown().rows().iter()), seed_faces()[0].clone());
    assert_eq!(engine.value("ada", "shown"), TARGET);
    assert_eq!(engine.value("ada", "fate"), 0);
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("ada", "fight"), ADA_FIGHT);
    assert_eq!(engine.value("bo", "fate"), BO_FATE);
    assert_eq!(engine.value("bo", "fight"), BO_FIGHT);
    assert_eq!(engine.value("bo", "shown"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(sheet(&engine, "ada")["fate_points"], ADA_FATE);
    assert_eq!(sheet(&engine, "bo")["fate_points"], BO_FATE);
    assert_eq!(sheet(&engine, "ada")["aspects"], json!([ADA_ASPECT]));
    assert_eq!(sheet(&engine, "bo")["aspects"], json!([BO_ASPECT]));
    assert_eq!(sheet(&engine, "ada")["physical_stress"], json!([1, 2]));

    // 1, 1, 3, 1 is fudge -2. No point remains, so the total is 0, not 2.
    let bare = engine.act("ada", "invoke", json!({"command_id": "invoke-bare"}));
    assert!(bare.off("hit"));
    assert_eq!(
        list(json!(engine.thrown().rows()[4..8]).rows().iter()),
        seed_faces()[1].clone()
    );
    assert_eq!(engine.value("ada", "shown"), 0);
    assert_eq!(engine.value("ada", "fate"), 0);
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("bo", "fate"), BO_FATE);
    assert_eq!(engine.value("bo", "shown"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(sheet(&engine, "bo")["skills"]["Fight"], BO_FIGHT);

    // 2, 3, 1, 3 is fudge 1. Bo's Fight is 4, so +2 makes 7. Ada stays at 0.
    let spent = engine.act("bo", "invoke", json!({"command_id": "invoke-bo"}));
    assert!(spent.on("hit"));
    assert_eq!(
        list(json!(engine.thrown().rows()[8..]).rows().iter()),
        seed_faces()[2].clone()
    );
    assert_eq!(
        engine.value("bo", "shown"),
        (fudge(&seed_faces()[2]) + BO_FIGHT) + 2
    );
    assert_eq!(engine.value("bo", "shown"), 7);
    assert_eq!(engine.value("bo", "fate"), BO_FATE - 1);
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(engine.value("bo", "fight"), BO_FIGHT);
    assert_eq!(engine.value("ada", "fate"), 0);
    assert_eq!(engine.value("ada", "shown"), 0);
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("ada", "fight"), ADA_FIGHT);
    assert_eq!(sheet(&engine, "ada")["fate_points"], ADA_FATE);
    assert_eq!(sheet(&engine, "bo")["fate_points"], BO_FATE);
    assert_eq!(sheet(&engine, "ada")["physical_stress"], json!([1, 2]));
    assert_eq!(sheet(&engine, "bo")["physical_stress"], json!([1, 2]));

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "fate"), 0);
    assert_eq!(restored.value("ada", "shown"), 0);
    assert_eq!(restored.value("ada", "mark"), 1);
    assert_eq!(restored.value("ada", "fight"), ADA_FIGHT);
    assert_eq!(restored.value("bo", "fate"), BO_FATE - 1);
    assert_eq!(restored.value("bo", "shown"), 7);
    assert_eq!(restored.value("bo", "mark"), 1);
    assert_eq!(restored.value("bo", "fight"), BO_FIGHT);
    assert_eq!(sheet(&restored, "ada")["aspects"], json!([ADA_ASPECT]));
    assert_eq!(sheet(&restored, "bo")["aspects"], json!([BO_ASPECT]));
    assert_eq!(sheet(&restored, "ada")["fate_points"], ADA_FATE);
    assert_eq!(sheet(&restored, "bo")["fate_points"], BO_FATE);
}
