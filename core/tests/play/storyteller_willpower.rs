//! Spend one Willpower for one automatic success. No die.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! engines.storyteller.willpower_success adds one automatic success per point
//! spent. apply_willpower boosts an existing roll. The seated route spends from
//! personal willpower and raises personal successes. Willpower of zero is refused
//! before the spend. Exploding tens, initiative, and health penalties stay on the
//! catalog. Storyteller stays a Python builtin.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

const ADA_DEX: i64 = 3;
const BO_DEX: i64 = 2;
const ADA_ATHLETICS: i64 = 2;
const BO_ATHLETICS: i64 = 3;
const ADA_WILL: i64 = 0;
const BO_WILL: i64 = 1;

fn party() -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 10,
            "max_hp": 10,
            "attributes": {"Dexterity": ADA_DEX, "Stamina": 2, "Wits": 2},
            "skills": {"Athletics": ADA_ATHLETICS, "Brawl": 1},
            "willpower": ADA_WILL
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 9,
            "max_hp": 9,
            "attributes": {"Dexterity": BO_DEX, "Stamina": 1, "Wits": 1},
            "skills": {"Athletics": BO_ATHLETICS, "Brawl": 0},
            "willpower": BO_WILL
        }
    ])
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_spends_willpower_and_raises_successes() {
    let doc = book(
        "storyteller_willpower",
        json!({"willpower": 1, "successes": 0}),
    );
    assert_eq!(diagnose(&doc), json!([]));
    let spend = by_id(&doc["procedures"], "willpower");
    assert_eq!(
        spend["cost"],
        json!([{"resource": "willpower", "amount": 1}])
    );
    assert_eq!(
        spend["available"],
        json!({"calc": "gte", "of": [{"ref": "resource.willpower"}, {"lit": 1}]})
    );
    assert_eq!(
        spend["steps"][0],
        json!({"op": "adjust", "resource": "successes", "amount": {"lit": 1}})
    );
    assert!(!set(spend["steps"].rows().iter().map(|step| &step["op"])).has("roll"));
    let profile = json!({
        "id": "storyteller-willpower",
        "name": "Storyteller willpower",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "willpower");
    assert_eq!(
        stored["cost"],
        json!([{"resource": "willpower", "amount": 1}])
    );
    assert_eq!(stored["available"], spend["available"]);
    assert_eq!(stored["steps"][0]["resource"], "successes");

    let refused = run(
        &book(
            "storyteller_willpower",
            json!({"willpower": 0, "successes": 0}),
        ),
        "willpower",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(refused["status"], "refused");
    assert_eq!(refused["reason"], "unavailable");

    let made = run(&doc, "willpower", json!({}), json!({"actor": "ada"}));
    assert_eq!(made["status"], "completed");
    assert_eq!(*kept_by(&made, "ada", "successes"), 1);
    assert_eq!(*kept_by(&made, "ada", "willpower"), 0);
    assert_eq!(*kept_by(&made, "ada", "hp"), 10);

    let mut runner = Runner::new(
        &book(
            "storyteller_willpower",
            json!({"willpower": 1, "successes": 0}),
        ),
        json!({}),
    );
    let first = runner.start("willpower", json!({}), "ada");
    assert_eq!(first["status"], "completed");
    assert_eq!(*runner.held("ada", "willpower"), 0);
    assert_eq!(*runner.held("ada", "successes"), 1);
    let again = runner.start("willpower", json!({}), "ada");
    assert_eq!(again["status"], "refused");
    assert_eq!(again["reason"], "unavailable");
    assert_eq!(*runner.held("ada", "willpower"), 0);
    assert_eq!(*runner.held("ada", "successes"), 1);
    let other = runner.start("willpower", json!({}), "bo");
    assert_eq!(other["status"], "completed");
    assert_eq!(*runner.held("bo", "willpower"), 0);
    assert_eq!(*runner.held("bo", "successes"), 1);
    assert_eq!(*runner.held("ada", "willpower"), 0);
    assert_eq!(*runner.held("ada", "successes"), 1);
}

fn open(shelf: &Shelf, campaign: &str, willpower: i64, successes: i64) -> Table {
    let doc = book(
        "storyteller_willpower",
        json!({"willpower": willpower, "successes": successes}),
    );
    shelf.save(json!({
        "id": "storyteller-willpower",
        "name": "Storyteller willpower",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Yard",
        "ruleset": "storyteller-willpower",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party()
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn the_compiler_spends_willpower_and_raises_successes() {
    let doc = book(
        "storyteller_willpower",
        json!({"willpower": 1, "successes": 0}),
    );
    assert_eq!(diagnose(&doc), json!([]));
    let profile = json!({
        "id": "storyteller-willpower",
        "name": "Storyteller willpower",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let imported = call("import_checks", json!([profile]));
    let steps = &by_id(&imported["draft"]["rules"]["procedures"], "willpower")["steps"];
    assert_eq!(
        steps[0],
        json!({
            "op": "effect",
            "effect": {
                "op": "adjust",
                "account": "actor.resource.successes",
                "delta": {"literal": 1}
            }
        })
    );
    assert_eq!(
        imported["draft"]["rules"]["procedures"][0]["costs"],
        json!([{"account": "actor.resource.willpower", "amount": {"literal": 1}}])
    );
    assert_eq!(
        imported["draft"]["rules"]["procedures"][0]["available"],
        json!({
            "kind": "compare",
            "op": "gte",
            "left": {"read": "actor.resource.willpower"},
            "right": {"literal": 1}
        })
    );
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "willpower");
    assert_eq!(stored["steps"][0]["resource"], "successes");
    assert_eq!(
        stored["cost"],
        json!([{"resource": "willpower", "amount": 1}])
    );
}

#[test]
fn a_new_campaign_spends_one_seat_and_refuses_empty_willpower() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "storyteller-willpower-rust", 1, 0);
    let offer = engine.offer("ada", "willpower");
    assert_eq!(offer["target"], "self");
    assert_eq!(offer["cost"], json!({"willpower": 1}));
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "willpower"), 1);
    assert_eq!(engine.value("bo", "willpower"), 1);
    assert_eq!(engine.value("ada", "successes"), 0);
    assert_eq!(engine.value("bo", "successes"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 9);

    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "willpower",
            json!({"target": "ada", "command_id": "will-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "willpower"), 1);
    assert_eq!(engine.value("bo", "willpower"), 1);

    let spent = engine.act("ada", "willpower", json!({"command_id": "will-ada-ok"}));
    assert_eq!(spent["outcome"]["id"], "resolved");
    assert!(spent["roll"].is_null());
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "willpower"), 0);
    assert_eq!(engine.value("ada", "successes"), 1);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "willpower"), 1);
    assert_eq!(engine.value("bo", "successes"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 9);
    assert_eq!(engine.sheet("ada")["attributes"]["Dexterity"], ADA_DEX);
    assert_eq!(engine.sheet("bo")["attributes"]["Dexterity"], BO_DEX);
    assert_eq!(
        engine.offer("ada", "willpower")["blocked"],
        "Requirement not met"
    );
    assert!(engine.offer("bo", "willpower").off("blocked"));

    let empty = denied(|| {
        engine.act(
            "ada",
            "willpower",
            json!({
                "command_id": "will-ada-again"
            }),
        )
    });
    assert!(empty.contains("Requirement not met"));
    assert_eq!(engine.value("ada", "willpower"), 0);
    assert_eq!(engine.value("ada", "successes"), 1);
    assert_eq!(engine.value("bo", "willpower"), 1);
    assert_eq!(engine.value("bo", "successes"), 0);

    let other = engine.act("bo", "willpower", json!({"command_id": "will-bo"}));
    assert_eq!(other["outcome"]["id"], "resolved");
    assert_eq!(engine.value("bo", "willpower"), 0);
    assert_eq!(engine.value("bo", "successes"), 1);
    assert_eq!(engine.value("ada", "willpower"), 0);
    assert_eq!(engine.value("ada", "successes"), 1);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "willpower"), 0);
    assert_eq!(restored.value("bo", "willpower"), 0);
    assert_eq!(restored.value("ada", "successes"), 1);
    assert_eq!(restored.value("bo", "successes"), 1);
    assert_eq!(restored.value("ada", "hp"), 10);
    assert_eq!(restored.value("bo", "hp"), 10);
}

#[test]
fn an_empty_willpower_campaign_refuses_before_the_spend() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "storyteller-willpower-empty", 0, 0);
    assert_eq!(
        engine.offer("ada", "willpower")["blocked"],
        "Requirement not met"
    );
    let before = engine.game();
    let empty = denied(|| engine.act("ada", "willpower", json!({"command_id": "will-empty"})));
    assert!(empty.contains("Requirement not met"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "willpower"), 0);
    assert_eq!(engine.value("ada", "successes"), 0);
    assert_eq!(engine.value("bo", "willpower"), 0);
    assert_eq!(engine.value("bo", "successes"), 0);
}
