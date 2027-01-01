//! Spend FitD stress for push yourself or assist. No die.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Push costs 2 stress. Assist costs 1. A spend that would pass the track max is
//! refused and leaves stress unchanged. Trauma fill and the extra die stay on
//! the catalog. FitD stays a Python builtin.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

const ADA_STRESS: i64 = 1;
const BO_STRESS: i64 = 2;
const ADA_PROWL: i64 = 2;
const BO_PROWL: i64 = 3;

fn party(ada_stress: &Value, bo_stress: &Value) -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 9,
            "max_hp": 9,
            "stress": ada_stress,
            "max_stress": 9,
            "trauma": 0,
            "actions": {"Prowl": ADA_PROWL, "Hunt": 1, "Skirmish": 1}
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 8,
            "max_hp": 8,
            "stress": bo_stress,
            "max_stress": 9,
            "trauma": 0,
            "actions": {"Prowl": BO_PROWL, "Hunt": 0, "Skirmish": 2}
        }
    ])
}

#[test]
fn the_procedure_raises_stress_and_refuses_a_full_track() {
    let doc = book("fitd_stress", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let push = by_id(&doc["procedures"], "push");
    assert_eq!(
        push["steps"][0],
        json!({"op": "adjust", "resource": "stress", "amount": {"ref": "value.push"}})
    );
    assert!(!list(push["steps"].rows().iter().map(|step| &step["op"])).has("roll"));
    let host = compile_profile(&json!({
        "id": "fitd-stress",
        "name": "FitD stress",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    }));
    assert!(host.on("ok"), "{}", host["diagnostics"]);

    let made = run(
        &book("fitd_stress", json!({"stress": 1})),
        "push",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(made["status"], "completed");
    assert_eq!(made["outputs"]["stress"], 3);
    assert_eq!(*kept_by(&made, "ada", "stress"), 3);
    assert_eq!(*kept_by(&made, "ada", "mark"), 1);

    let assist = run(
        &book("fitd_stress", json!({"stress": 1})),
        "assist",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(assist["outputs"]["stress"], 2);

    let refused = run(
        &book("fitd_stress", json!({"stress": 8})),
        "push",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(refused["status"], "refused");
    assert_eq!(refused["reason"], "unavailable");
    assert_eq!(*kept_by(&refused, "ada", "stress"), 8);
    assert_eq!(*kept_by(&refused, "ada", "mark"), 0);
}

fn open(shelf: &Shelf, campaign: &str, ada_stress: i64, bo_stress: i64) -> Table {
    let doc = book("fitd_stress", json!({}));
    shelf.save(json!({
        "id": "fitd-stress",
        "name": "FitD stress",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Alley",
        "ruleset": "fitd-stress",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party(&json!(ada_stress), &json!(bo_stress))
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_raises_one_seats_stress_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "fitd-stress-rust", ADA_STRESS, BO_STRESS);
    assert!(engine.offer("ada", "push").off("blocked"));
    assert_eq!(engine.value("ada", "stress"), ADA_STRESS);
    assert_eq!(engine.value("bo", "stress"), BO_STRESS);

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

    let pushed = engine.act("ada", "push", json!({"command_id": "push-cost"}));
    assert!(pushed.on("hit"));
    assert_eq!(engine.value("ada", "stress"), ADA_STRESS + 2);
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("bo", "stress"), BO_STRESS);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.sheet("ada")["stress"], ADA_STRESS);

    let assisted = engine.act("bo", "assist", json!({"command_id": "assist-cost"}));
    assert!(assisted.on("hit"));
    assert_eq!(engine.value("bo", "stress"), BO_STRESS + 1);
    assert_eq!(engine.value("ada", "stress"), ADA_STRESS + 2);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "stress"), ADA_STRESS + 2);
    assert_eq!(restored.value("bo", "stress"), BO_STRESS + 1);
}

#[test]
fn a_full_track_refuses_and_leaves_stress() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "fitd-stress-full", 8, BO_STRESS);
    assert_eq!(
        engine.offer("ada", "push")["blocked"],
        "Requirement not met"
    );
    let before = engine.game();
    denied(|| engine.act("ada", "push", json!({"command_id": "push-full"})));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.value("ada", "stress"), 8);
    assert_eq!(engine.value("ada", "mark"), 0);
}
