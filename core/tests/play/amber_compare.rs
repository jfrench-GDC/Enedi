//! Compare this seat's Warfare rank with an authored opponent. No die.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Lower number wins. Zero is unranked / human on the catalog. A tie succeeds.
//! Footing overrides, powers, the creation auction, and stuff stay on the catalog.
//! Amber stays a Python builtin.

use serde_json::{json, Value};

use crate::books::*;
use crate::table::*;
use crate::written::*;

const TARGET: i64 = 2;
const ADA_WARFARE: i64 = 4;
const BO_WARFARE: i64 = 2;
const ADA_STRENGTH: i64 = 3;
const BO_STRENGTH: i64 = 5;
const ADA_PSYCHE: i64 = 6;
const BO_PSYCHE: i64 = 1;

fn party(ada_warfare: i64, bo_warfare: i64) -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 10,
            "max_hp": 10,
            "ranks": {
                (COMPARE_RANK): ada_warfare,
                "Strength": ADA_STRENGTH,
                "Psyche": ADA_PSYCHE,
                "Endurance": 4
            },
            "stuff": 1
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 9,
            "max_hp": 9,
            "ranks": {
                (COMPARE_RANK): bo_warfare,
                "Strength": BO_STRENGTH,
                "Psyche": BO_PSYCHE,
                "Endurance": 3
            },
            "stuff": -1
        }
    ])
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_uses_lower_wins_and_not_a_die() {
    let doc = book("amber_compare", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let steps = &by_id(&doc["procedures"], "compare")["steps"];
    assert!(!list(steps.rows().iter().map(|step| &step["op"])).has("roll"));
    assert_eq!(
        steps[0],
        json!({
            "op": "compare",
            "as": "margin",
            "left": {"ref": "resource.rank"},
            "right": {"ref": "value.target"},
            "lower_wins": true
        })
    );
    assert_eq!(
        steps[1]["value"],
        json!({"calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}]})
    );
    let grant = steps
        .rows()
        .iter()
        .find(|step| step["op"] == "branch" && step["when"] == json!({"ref": "success"}))
        .unwrap()
        .clone();
    assert_eq!(
        grant["then"],
        json!([{"op": "adjust", "resource": "mark", "amount": {"lit": 1}}])
    );
    assert!(!grant["else"].truthy());
    let profile = json!({
        "id": "amber-compare",
        "name": "Rank compare",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "compare");
    assert!(stored["steps"][0].on("lower_wins"));
    assert_eq!(stored["steps"][0]["left"], json!({"ref": "resource.rank"}));
    assert_eq!(stored["steps"][0]["right"], json!({"ref": "value.target"}));
}

#[test]
fn outranked_leaves_the_mark_and_a_tie_marks_the_pass() {
    let worse = run(
        &book(
            "amber_compare",
            json!({"target": TARGET, "rank": ADA_WARFARE}),
        ),
        "compare",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(worse["outputs"]["margin"], TARGET - ADA_WARFARE);
    assert!(worse["outputs"].off("success"));
    assert_eq!(worse["outputs"]["mark"], 0);
    assert_eq!(*kept_by(&worse, "ada", "rank"), ADA_WARFARE);
    assert_eq!(*kept_by(&worse, "ada", "hp"), 10);
    assert_eq!(*kept_by(&worse, "ada", "mark"), 0);

    let mut runner = Runner::new(&book("amber_compare", json!({"target": TARGET})), json!({}));
    runner.hold("bo", "rank", json!(BO_WARFARE));
    let tied = runner.start("compare", json!({}), "bo");
    assert_eq!(tied["outputs"]["margin"], 0);
    assert!(tied["outputs"].on("success"));
    assert_eq!(tied["outputs"]["mark"], 1);
    assert_eq!(*kept_by(&tied, "bo", "hp"), 10);
    assert_eq!(*kept_by(&tied, "bo", "rank"), BO_WARFARE);
    assert_eq!(*kept_by(&tied, "bo", "mark"), 1);

    let better = run(
        &book("amber_compare", json!({"target": TARGET, "rank": 1})),
        "compare",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(better["outputs"]["margin"], 1);
    assert!(better["outputs"].on("success"));
    assert_eq!(better["outputs"]["mark"], 1);
}

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book("amber_compare", json!({"target": TARGET}));
    shelf.save(json!({
        "id": "amber-compare",
        "name": "Rank compare",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Corridor",
        "ruleset": "amber-compare",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party(ADA_WARFARE, BO_WARFARE)
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn the_compiler_compares_the_rank_with_the_target() {
    let doc = book("amber_compare", json!({"target": TARGET}));
    assert_eq!(diagnose(&doc), json!([]));
    let profile = json!({
        "id": "amber-compare",
        "name": "Rank compare",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "compare");
    assert!(stored["steps"][0].on("lower_wins"));
    assert_eq!(stored["steps"][0]["left"], json!({"ref": "resource.rank"}));
    assert_eq!(stored["steps"][0]["right"], json!({"ref": "value.target"}));
    assert!(!list(stored["steps"].rows().iter().map(|step| &step["op"])).has("roll"));
}

#[test]
fn a_new_campaign_uses_one_seats_rank_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "amber-rust");
    let offer = engine.offer("ada", "compare");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "rank"), ADA_WARFARE);
    assert_eq!(engine.value("bo", "rank"), BO_WARFARE);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 9);
    assert_eq!(engine.sheet("ada")["ranks"][COMPARE_RANK], ADA_WARFARE);
    assert_eq!(engine.sheet("bo")["ranks"][COMPARE_RANK], BO_WARFARE);

    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "compare",
            json!({"target": "ada", "command_id": "compare-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "rank"), BO_WARFARE);

    let missed = engine.act("ada", "compare", json!({"command_id": "compare-miss"}));
    assert!(missed.off("hit"));
    assert!(missed["roll"].is_null());
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "rank"), ADA_WARFARE);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "rank"), BO_WARFARE);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["ranks"]["Strength"], BO_STRENGTH);
    assert_eq!(engine.sheet("ada")["ranks"]["Psyche"], ADA_PSYCHE);

    let tied = engine.act("bo", "compare", json!({"command_id": "compare-tie"}));
    assert!(tied.on("hit"));
    assert!(tied["roll"].is_null());
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("bo", "rank"), BO_WARFARE);
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.value("ada", "rank"), ADA_WARFARE);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["ranks"]["Psyche"], BO_PSYCHE);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 0);
    assert_eq!(restored.value("ada", "rank"), ADA_WARFARE);
    assert_eq!(restored.value("bo", "mark"), 1);
    assert_eq!(restored.value("bo", "rank"), BO_WARFARE);
    assert_eq!(restored.value("ada", "hp"), 10);
}
