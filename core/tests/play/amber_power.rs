//! Use an authored Amber power flag. No die, and no behaviour from the name.
//!
//! The catalog leaves powers as fiction. This seat reads `resource.power`.
//! A flag of one or more grants the declared fact. A flag of zero is refused.
//! Amber stays a Python builtin.

use serde_json::{json, Value};

use crate::books::*;
use crate::table::*;
use crate::written::*;

const POWER_TEXT: &str = "The declared working opens a path that rank alone does not settle.";

fn party() -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 10,
            "max_hp": 10,
            "ranks": {"Warfare": 4, "Strength": 3, "Psyche": 6, "Endurance": 4},
            "powers": ["Pattern Imprint"],
            "stuff": 1
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 9,
            "max_hp": 9,
            "ranks": {"Warfare": 2, "Strength": 5, "Psyche": 1, "Endurance": 3},
            "powers": [],
            "stuff": 0
        }
    ])
}

#[test]
fn the_procedure_reads_the_flag_and_not_the_power_name() {
    let doc = book("amber_power", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let power = by_id(&doc["procedures"], "power");
    assert!(!list(power["steps"].rows().iter().map(|step| &step["op"])).has("roll"));
    assert_eq!(
        power["available"],
        json!({"calc": "gte", "of": [{"ref": "resource.power"}, {"lit": 1}]})
    );
    assert!(!text(&doc).contains("Pattern"));
    let host = compile_profile(&json!({
        "id": "amber-power",
        "name": "Declared power",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    }));
    assert!(host.on("ok"), "{}", host["diagnostics"]);

    let refused = run(
        &book("amber_power", json!({"power": 0})),
        "power",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(refused["status"], "refused");
    assert_eq!(*kept_by(&refused, "ada", "mark"), 0);

    let made = run(
        &book("amber_power", json!({"power": 1})),
        "power",
        json!({}),
        json!({"actor": "bo"}),
    );
    assert_eq!(made["status"], "completed");
    assert_eq!(made["events"][0]["payload"]["fact"], POWER_FACT);
    assert_eq!(*kept_by(&made, "bo", "mark"), 1);
}

fn knows(engine: &Table, actor: &str) -> bool {
    engine.knows(actor, POWER_FACT)
}

fn open(shelf: &Shelf, campaign: &str, power: i64) -> Table {
    let doc = book("amber_power", json!({"power": power}));
    shelf.save(json!({
        "id": "amber-power",
        "name": "Declared power",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Hall",
        "ruleset": "amber-power",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party(),
        "facts": [{"id": POWER_FACT, "text": POWER_TEXT, "known_by": []}],
        "journal": [
            {
                "id": POWER_FACT,
                "title": "The Declared Working",
                "text": POWER_TEXT,
                "unlock": {"on": "learn", "fact": POWER_FACT}
            }
        ]
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_grants_one_seat_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "amber-power-rust", 1);
    assert!(engine.offer("ada", "power").off("blocked"));
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "power",
            json!({"target": "ada", "command_id": "power-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);

    let used = engine.act("ada", "power", json!({"command_id": "power-ada-self"}));
    assert_eq!(used["outcome"]["id"], "success");
    assert!(knows(&engine, "ada"));
    assert!(!knows(&engine, "bo"));
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.sheet("ada")["powers"], json!(["Pattern Imprint"]));
    assert_eq!(engine.sheet("bo")["powers"].or(json!([])), json!([]));

    engine.replays();

    let restored = engine.reopened();
    assert!(knows(&restored, "ada"));
    assert_eq!(restored.value("ada", "mark"), 1);
}

#[test]
fn a_zero_flag_is_refused_on_the_seated_route() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "amber-power-none", 0);
    assert_eq!(
        engine.offer("ada", "power")["blocked"],
        "Requirement not met"
    );
    let before = engine.game();
    denied(|| engine.act("ada", "power", json!({"command_id": "power-none"})));
    assert_eq!(engine.game(), before);
    assert!(!knows(&engine, "ada"));
}
