//! Spend one investigative pool point to buy an extra Gumshoe clue.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! A pool of one or more pays the spend and grants the extra fact. A pool of
//! zero is refused. The core clue stays on its own document. Gumshoe stays a
//! Python builtin.

use serde_json::{json, Value};

use crate::books::*;
use crate::table::*;
use crate::written::*;

const ADA_RATING: i64 = 0;
const BO_RATING: i64 = 2;
const EXTRA_TEXT: &str =
    "The peeled blotter names a second dockside locker under the same case number.";

fn party(ada_rating: i64, bo_rating: i64) -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 8,
            "max_hp": 8,
            "investigative": {(CLUE_ABILITY): ada_rating, "Streetwise": 1},
            "general": {"Athletics": 4, "Health": 8, "Stability": 8}
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 9,
            "max_hp": 9,
            "investigative": {(CLUE_ABILITY): bo_rating, "Streetwise": 3},
            "general": {"Athletics": 5, "Health": 9, "Stability": 9}
        }
    ])
}

#[test]
fn the_procedure_spends_the_pool_and_grants_the_extra_fact() {
    let doc = book("gumshoe_spend", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let spend = by_id(&doc["procedures"], "spend");
    assert_eq!(spend["cost"], json!([{"resource": "rating", "amount": 1}]));
    let host = compile_profile(&json!({
        "id": "gumshoe-spend",
        "name": "Spend for an extra clue",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    }));
    assert!(host.on("ok"), "{}", host["diagnostics"]);

    let refused = run(
        &book("gumshoe_spend", json!({"rating": 0})),
        "spend",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(refused["status"], "refused");
    assert_eq!(*kept_by(&refused, "ada", "rating"), 0);

    let made = run(
        &book("gumshoe_spend", json!({"rating": 2})),
        "spend",
        json!({}),
        json!({"actor": "bo"}),
    );
    assert_eq!(made["status"], "completed");
    assert_eq!(made["events"][0]["payload"]["fact"], CLUE_EXTRA_FACT);
    assert_eq!(*kept_by(&made, "bo", "rating"), 1);
}

fn knows(engine: &Table, actor: &str) -> bool {
    engine.knows(actor, CLUE_EXTRA_FACT)
}

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book("gumshoe_spend", json!({}));
    shelf.save(json!({
        "id": "gumshoe-spend",
        "name": "Spend for an extra clue",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Foyer",
        "ruleset": "gumshoe-spend",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party(ADA_RATING, BO_RATING),
        "facts": [{"id": CLUE_EXTRA_FACT, "text": EXTRA_TEXT, "known_by": []}],
        "journal": [
            {
                "id": CLUE_EXTRA_FACT,
                "title": "The Second Locker",
                "text": EXTRA_TEXT,
                "unlock": {"on": "learn", "fact": CLUE_EXTRA_FACT}
            }
        ]
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_spends_one_seat_and_refuses_the_empty_pool() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "gumshoe-spend-rust");
    assert!(engine.offer("bo", "spend").off("blocked"));
    assert_eq!(engine.value("ada", "rating"), ADA_RATING);
    assert_eq!(engine.value("bo", "rating"), BO_RATING);
    assert_eq!(
        engine.offer("ada", "spend")["blocked"],
        "Requirement not met"
    );
    let before = engine.game();
    denied(|| engine.act("ada", "spend", json!({"command_id": "spend-empty"})));
    assert_eq!(engine.game(), before);
    assert!(!knows(&engine, "ada"));

    let found = engine.act("bo", "spend", json!({"command_id": "spend-extra"}));
    assert_eq!(found["outcome"]["id"], "resolved");
    assert!(knows(&engine, "bo"));
    assert!(!knows(&engine, "ada"));
    assert_eq!(engine.value("bo", "rating"), BO_RATING - 1);
    assert_eq!(engine.value("ada", "rating"), ADA_RATING);
    assert_eq!(engine.sheet("bo")["investigative"][CLUE_ABILITY], BO_RATING);

    engine.replays();

    let restored = engine.reopened();
    assert!(knows(&restored, "bo"));
    assert_eq!(restored.value("bo", "rating"), BO_RATING - 1);
}
