//! Add the acting seat's sheet modifier to a d20 check.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! The die is summed, then that character's own modifier is added, and a tie
//! meets the difficulty. One point under leaves the sheet and the other character
//! alone. Ember stays a Python builtin.

use serde_json::json;

use crate::table::*;
use crate::written::*;

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book("ability_check", json!({}));
    shelf.save(json!({
        "id": "ember-check",
        "name": "Ability check",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Hollow",
        "ruleset": "ember-check",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [
            {"id": "ada", "name": "Ada", "hp": 10, "abilities": {"STR": 4, "WIS": 0}},
            {"id": "bo", "name": "Bo", "hp": 10, "abilities": {"STR": 1, "WIS": 7}}
        ]
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn the_compiler_adds_the_modifier_after_the_die() {
    let doc = book("ability_check", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let profile = json!({
        "id": "ember-check",
        "name": "Ability check",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let imported = call("import_checks", json!([profile]));
    let steps = &by_id(&imported["draft"]["rules"]["procedures"], "check")["steps"];
    assert_eq!(steps[0]["op"], "sum");
    assert_eq!(
        steps[1]["right"],
        json!({"read": "actor.resource.modifier"})
    );
    assert_eq!(steps[2]["right"], json!({"read": "settings.value.target"}));
    assert_eq!(steps[3]["op"], "pass");
    assert_eq!(
        steps[4]["pass"],
        json!([{"op": "adjust", "account": "actor.resource.mark", "delta": {"literal": 1}}])
    );
    assert_eq!(steps[4]["fail"], json!([]));
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "check");
    assert_eq!(stored["steps"][0]["mode"], "sum");
    assert_eq!(
        stored["steps"][1]["value"]["of"][1],
        json!({"ref": "resource.modifier"})
    );
}

#[test]
fn a_new_campaign_uses_one_seats_modifier_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "ember-rust");
    let offer = engine.offer("ada", "check");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "modifier"), 0);
    assert_eq!(engine.value("bo", "modifier"), 7);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 10);

    // Seed 7's first two d20s are 11 then 5. Replay starts that stream over.
    engine.roll_with(Dice::Seed(7));
    let missed = engine.act("ada", "check", json!({"command_id": "check-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(missed["roll"], 11);
    assert_eq!(engine.value("ada", "modifier"), 0);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "modifier"), 7);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["abilities"]["WIS"], 7);
    assert_eq!(engine.sheet("ada")["abilities"]["STR"], 4);

    let rolled = engine.thrown();
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "check",
            json!({"target": "ada", "command_id": "check-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), rolled);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "modifier"), 7);

    let tied = engine.act("bo", "check", json!({"command_id": "check-tie"}));
    assert!(tied.on("hit"));
    assert_eq!(tied["roll"], 5);
    assert_eq!(engine.value("bo", "modifier"), 7);
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.value("ada", "modifier"), 0);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["abilities"]["STR"], 1);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 0);
    assert_eq!(restored.value("ada", "modifier"), 0);
    assert_eq!(restored.value("bo", "mark"), 1);
    assert_eq!(restored.value("bo", "modifier"), 7);
    assert_eq!(restored.value("ada", "hp"), 10);
}
