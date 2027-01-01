//! Find a core clue from this seat's own investigative rating with no die.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! A rating of one or more finds the core clue. Spend buys extras on the catalog.
//! A rating of zero fails untrained and leaves the fact unset. The other seat's
//! rating is not read. General ability tests, contests, damage, and Health or
//! Stability refresh stay on the catalog. Gumshoe stays a Python builtin.

use serde_json::{json, Value};

use crate::books::*;
use crate::table::*;
use crate::written::*;

// Ada is untrained. Bo holds Evidence Collection at 2. Streetwise stays unread.
const ADA_RATING: i64 = 0;
const BO_RATING: i64 = 2;
const ADA_STREET: i64 = 1;
const BO_STREET: i64 = 3;
const ADA_ATHLETICS: i64 = 4;
const BO_ATHLETICS: i64 = 5;
const CLUE_TEXT: &str = "A torn corner of the blotter still carries a telegraph address. Someone peeled the rest away in a hurry, leaving only the case number and a dockside code.";

fn party(ada_rating: &Value, bo_rating: &Value) -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 8,
            "max_hp": 8,
            "investigative": {(CLUE_ABILITY): ada_rating, "Streetwise": ADA_STREET},
            "general": {"Athletics": ADA_ATHLETICS, "Health": 8, "Stability": 8}
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 9,
            "max_hp": 9,
            "investigative": {(CLUE_ABILITY): bo_rating, "Streetwise": BO_STREET},
            "general": {"Athletics": BO_ATHLETICS, "Health": 9, "Stability": 9}
        }
    ])
}

fn knows(engine: &Table, actor: &str) -> bool {
    engine.knows(actor, CLUE_FACT)
}

fn pages(engine: &Table, actor: &str) -> Value {
    list(
        engine
            .journal(actor)
            .rows()
            .iter()
            .map(|entry| &entry["id"]),
    )
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_grants_the_fact_and_uses_no_die() {
    let doc = book("gumshoe_clue", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let steps = &by_id(&doc["procedures"], "clue")["steps"];
    assert!(!list(steps.rows().iter().map(|step| &step["op"])).has("roll"));
    assert_eq!(
        steps[0],
        json!({"op": "emit", "for": "scenario", "event": "learn", "payload": {"fact": CLUE_FACT}})
    );
    let clue = by_id(&doc["procedures"], "clue");
    assert_eq!(
        clue["available"],
        json!({"calc": "gte", "of": [{"ref": "resource.rating"}, {"lit": 1}]})
    );
    let profile = json!({
        "id": "gumshoe-clue",
        "name": "Find the clue",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "clue");
    assert_eq!(stored["steps"][0]["payload"]["fact"], CLUE_FACT);
    assert_eq!(stored["available"], clue["available"]);
}

#[test]
fn untrained_leaves_the_fact_and_a_trained_rating_grants_it() {
    let refused = run(
        &book("gumshoe_clue", json!({"rating": 0})),
        "clue",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(refused["status"], "refused");
    assert_eq!(refused["reason"], "unavailable");
    assert_eq!(refused["events"], json!([]));

    let granted = run(
        &book("gumshoe_clue", json!({"rating": 2})),
        "clue",
        json!({}),
        json!({"actor": "bo"}),
    );
    assert_eq!(granted["status"], "completed");
    assert_eq!(
        granted["events"],
        json!([
            {"id": "learn", "for": "scenario", "payload": {"fact": CLUE_FACT}, "source": "clue"}
        ])
    );
}

fn open(shelf: &Shelf, campaign: &str, ada_rating: i64, bo_rating: i64, doc: &Value) -> Table {
    let doc = if doc.is_null() {
        book("gumshoe_clue", json!({}))
    } else {
        doc.clone()
    };
    shelf.save(json!({
        "id": "gumshoe-clue",
        "name": "Find the clue",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Foyer",
        "ruleset": "gumshoe-clue",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party(&json!(ada_rating), &json!(bo_rating)),
        "facts": [{"id": CLUE_FACT, "text": CLUE_TEXT, "known_by": []}],
        "journal": [
            {
                "id": CLUE_FACT,
                "title": "The Torn Blotter",
                "text": CLUE_TEXT,
                "unlock": {"on": "learn", "fact": CLUE_FACT}
            }
        ]
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn the_compiler_grants_the_declared_fact_and_the_pin_keeps_a_branch() {
    let shelf = &Shelf::new();
    let doc = book("gumshoe_clue", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let mut profile = json!({
        "id": "gumshoe-clue",
        "name": "Find the clue",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut imported = call("import_checks", json!([profile]));
    let steps = by_id(&imported["draft"]["rules"]["procedures"], "clue")["steps"].clone();
    assert_eq!(
        steps[0]["effect"],
        json!({"op": "grant", "fact": format!("actor.fact.{}", CLUE_FACT)})
    );
    assert_eq!(
        imported["draft"]["rules"]["procedures"][0]["available"],
        json!({
            "kind": "compare",
            "op": "gte",
            "left": {"read": "actor.resource.rating"},
            "right": {"literal": 1}
        })
    );
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = &host["plan"]["document"]["procedures"][0];
    assert_eq!(stored["steps"][0]["op"], "emit");
    assert_eq!(stored["steps"][0]["payload"]["fact"], CLUE_FACT);
    let mut branched = book("gumshoe_clue", json!({}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [
                {
                    "op": "emit",
                    "for": "scenario",
                    "event": "learn",
                    "payload": {"fact": CLUE_FACT}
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
        "emit"
    );
    let engine = open(shelf, "gumshoe-branched", ADA_RATING, BO_RATING, &branched);
    let found = engine.act("bo", "clue", json!({"command_id": "clue-branched"}));
    assert_eq!(found["outcome"]["id"], "resolved");
    assert!(knows(&engine, "bo"));
    assert!(!knows(&engine, "ada"));
    assert_eq!(pages(&engine, "bo"), json!([CLUE_FACT]));
}

#[test]
fn the_pin_keeps_a_branch_that_takes_its_first_arm() {
    let shelf = &Shelf::new();
    let doc = book("gumshoe_clue", json!({}));
    let mut profile = json!({
        "id": "gumshoe-clue",
        "name": "Find the clue",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut branched = book("gumshoe_clue", json!({}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"lit": true, "type": "boolean"},
            "then": [
                {
                    "op": "emit",
                    "for": "scenario",
                    "event": "learn",
                    "payload": {"fact": CLUE_FACT}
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
        "emit"
    );
    let engine = open(shelf, "gumshoe-branched", ADA_RATING, BO_RATING, &branched);
    let found = engine.act("bo", "clue", json!({"command_id": "clue-branched"}));
    assert_eq!(found["outcome"]["id"], "resolved");
    assert!(knows(&engine, "bo"));
    assert!(!knows(&engine, "ada"));
    assert_eq!(pages(&engine, "bo"), json!([CLUE_FACT]));
}

#[test]
fn a_new_campaign_grants_one_seat_and_refuses_the_untrained() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "gumshoe-rust", ADA_RATING, BO_RATING, &Value::Null);
    let offer = engine.offer("bo", "clue");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "rating"), ADA_RATING);
    assert_eq!(engine.value("bo", "rating"), BO_RATING);
    assert_eq!(
        engine.offer("ada", "clue")["blocked"],
        "Requirement not met"
    );
    assert!(!knows(&engine, "ada"));
    assert!(!knows(&engine, "bo"));
    assert!(!pages(&engine, "ada").has(CLUE_FACT));
    assert!(!pages(&engine, "bo").has(CLUE_FACT));

    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "clue",
            json!({"target": "ada", "command_id": "clue-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert!(!knows(&engine, "ada"));
    assert!(!knows(&engine, "bo"));

    let untrained = denied(|| engine.act("ada", "clue", json!({"command_id": "clue-miss"})));
    assert!(untrained.contains("Requirement not met"));
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "rating"), ADA_RATING);
    assert!(!knows(&engine, "ada"));
    assert!(!knows(&engine, "bo"));
    assert!(!pages(&engine, "ada").has(CLUE_FACT));
    assert_eq!(
        engine.sheet("ada")["investigative"]["Streetwise"],
        ADA_STREET
    );
    assert_eq!(engine.sheet("bo")["investigative"][CLUE_ABILITY], BO_RATING);

    let found = engine.act("bo", "clue", json!({"command_id": "clue-found"}));
    assert_eq!(found["outcome"]["id"], "resolved");
    assert!(found["roll"].is_null());
    assert_eq!(engine.thrown(), json!([]));
    assert!(knows(&engine, "bo"));
    assert!(!knows(&engine, "ada"));
    assert_eq!(pages(&engine, "bo"), json!([CLUE_FACT]));
    assert!(!pages(&engine, "ada").has(CLUE_FACT));
    assert_eq!(engine.value("bo", "rating"), BO_RATING);
    assert_eq!(engine.value("ada", "rating"), ADA_RATING);
    let page = by_id(&engine.journal("bo"), CLUE_FACT).clone();
    assert!(page["text"].s().to_lowercase().contains("blotter"));
    assert_eq!(engine.sheet("bo")["general"]["Athletics"], BO_ATHLETICS);
    assert_eq!(
        engine.sheet("ada")["investigative"][CLUE_ABILITY],
        ADA_RATING
    );

    engine.replays();

    let restored = engine.reopened();
    assert!(knows(&restored, "bo"));
    assert!(!knows(&restored, "ada"));
    assert_eq!(pages(&restored, "bo"), json!([CLUE_FACT]));
    assert_eq!(restored.value("bo", "rating"), BO_RATING);
    assert_eq!(restored.value("ada", "rating"), ADA_RATING);
}
