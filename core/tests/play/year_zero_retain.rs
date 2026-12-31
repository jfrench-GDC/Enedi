//! Keep Year Zero hits, then push by re-rolling only the rest.
//!
//! The catalog generated push re-rolls the whole pool. This seat stores hits from
//! the skill test and re-rolls `dice - kept`. A push before the test is refused.
//! Year Zero stays an authored pool family.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

const SUCCESS_ON: i64 = 6;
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

#[test]
fn the_procedure_keeps_hits_and_rerolls_the_rest() {
    let doc = book(
        "year_zero_retain",
        json!({"dice": 4, "success_on": SUCCESS_ON, "need": 2}),
    );
    assert_eq!(diagnose(&doc), json!([]));
    let host = compile_profile(&json!({
        "id": "year-zero-retain",
        "name": "Year Zero retain",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    }));
    assert!(host.on("ok"), "{}", host["diagnostics"]);

    let mut runner = Runner::new(&doc, json!({"seed": 1, "force": {"die": [3, 2, 4, 6]}}));
    let refused = runner.start("push", json!({}), "ada");
    assert_eq!(refused["status"], "refused");
    assert_eq!(*kept_by(&refused, "ada", "kept"), 0);
    assert_eq!(*kept_by(&refused, "ada", "attribute_damage"), 0);

    let tested = runner.start("test", json!({}), "ada");
    assert_eq!(tested["outputs"]["hits"], 1);
    assert!(tested["outputs"].off("success"));
    assert_eq!(*kept_by(&tested, "ada", "kept"), 1);
    assert_eq!(*kept_by(&tested, "ada", "rolled"), 1);

    runner.session["force"] = json!({"die": [6, 1, 5]});
    let pushed = runner.start("push", json!({}), "ada");
    assert_eq!(pushed["status"], "completed");
    assert_eq!(pushed["captures"]["die"]["faces"], json!([6, 1, 5]));
    assert_eq!(pushed["outputs"]["fresh"], 1);
    assert_eq!(pushed["outputs"]["kept"], 2);
    assert!(pushed["outputs"].on("success"));
    assert_eq!(*kept_by(&pushed, "ada", "attribute_damage"), 1);

    let again = runner.start("push", json!({}), "ada");
    assert_eq!(again["status"], "refused");
    assert_eq!(*runner.held("ada", "kept"), 2);
    assert_eq!(*runner.held("ada", "attribute_damage"), 1);
}

fn open(shelf: &Shelf, campaign: &str, dice: i64, need: i64) -> Table {
    let doc = book(
        "year_zero_retain",
        json!({"dice": dice, "success_on": SUCCESS_ON, "need": need}),
    );
    shelf.save(json!({
        "id": "year-zero-retain",
        "name": "Year Zero retain",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Ridge",
        "ruleset": "year-zero-retain",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party()
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_keeps_hits_and_rerolls_only_the_rest() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "year-zero-retain-rust", 3, 1);
    assert!(engine.offer("ada", "test").off("blocked"));
    assert_eq!(
        engine.offer("ada", "push")["blocked"],
        "Requirement not met"
    );
    engine.roll_with(Dice::Seed(7));

    let before = engine.game();
    denied(|| engine.act("ada", "push", json!({"command_id": "push-early"})));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.value("ada", "attribute_damage"), 0);

    // Seed 7: 3,2,4 misses. Push re-rolls three dice: 6,1,1.
    let missed = engine.act("ada", "test", json!({"command_id": "test-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(engine.thrown(), json!([3, 2, 4]));
    assert_eq!(engine.value("ada", "kept"), 0);
    assert_eq!(engine.value("ada", "rolled"), 1);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert!(engine.offer("ada", "push").off("blocked"));

    let pushed = engine.act("ada", "push", json!({"command_id": "push-keep"}));
    assert!(pushed.on("hit"));
    assert_eq!(engine.thrown(), json!([3, 2, 4, 6, 1, 1]));
    assert_eq!(engine.value("ada", "kept"), 1);
    assert_eq!(engine.value("ada", "attribute_damage"), 1);
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("bo", "kept"), 0);
    assert_eq!(engine.value("bo", "attribute_damage"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.sheet("ada")["skills"]["Fight"], ADA_FIGHT);
    assert_eq!(engine.sheet("bo")["skills"]["Fight"], BO_FIGHT);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "kept"), 1);
    assert_eq!(restored.value("ada", "attribute_damage"), 1);
    assert_eq!(restored.value("bo", "kept"), 0);
}
