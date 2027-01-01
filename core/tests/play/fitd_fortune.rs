//! Roll an authored fortune pool, or two dice keep-lowest when zero.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! A six marks the pass. A four or five is a partial that still succeeds. Under
//! four fails and leaves stress and the other seat alone. Action, zero-dice, and
//! resistance stay on their documents. FitD stays a Python builtin.

use serde_json::{json, Value};

use crate::books::*;
use crate::table::*;
use crate::written::*;

// Seed 7's first d6s are 3, 2, 4, then 6, 1, 1. Authored pool 3 keeps 4 (partial).
// Bo's same pool of three keeps 6 and marks. Stress and Hunt stay unread as pool.
const ADA_PROWL: i64 = 2;
const BO_PROWL: i64 = 3;
const ADA_HUNT: i64 = 1;
const BO_HUNT: i64 = 0;
const ADA_STRESS: i64 = 1;
const BO_STRESS: i64 = 2;
const POOL: i64 = 3;

fn party() -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 9,
            "max_hp": 9,
            "stress": ADA_STRESS,
            "max_stress": 9,
            "trauma": 0,
            "actions": {"Prowl": ADA_PROWL, "Hunt": ADA_HUNT, "Skirmish": 1}
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 8,
            "max_hp": 8,
            "stress": BO_STRESS,
            "max_stress": 9,
            "trauma": 0,
            "actions": {"Prowl": BO_PROWL, "Hunt": BO_HUNT, "Skirmish": 2}
        }
    ])
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_branches_on_value_zero_and_reuses_the_partial_band() {
    let doc = book("fitd_fortune", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let steps = &by_id(&doc["procedures"], "fortune")["steps"];
    assert_eq!(steps[0]["op"], "branch");
    assert_eq!(steps[0]["when"], json!({"ref": "value.zero"}));
    assert_eq!(
        steps[0]["then"],
        json!([
            {
                "op": "roll",
                "as": "die",
                "count": {"lit": 2},
                "sides": 6,
                "mode": "sum",
                "keep": "lowest",
                "keep_n": 1
            }
        ])
    );
    assert_eq!(
        steps[0]["else"],
        json!([
            {
                "op": "roll",
                "as": "die",
                "count": {"ref": "resource.rating"},
                "sides": 6,
                "mode": "sum",
                "keep": "highest",
                "keep_n": 1
            }
        ])
    );
    assert_eq!(steps[1]["op"], "set");
    assert_eq!(steps[1]["name"], "total");
    assert_eq!(steps[1]["value"], json!({"read": "die", "reading": "sum"}));
    assert_eq!(steps[2]["op"], "compare");
    assert_eq!(steps[2]["right"], json!({"lit": 4}));
    let full = steps
        .rows()
        .iter()
        .find(|step| step["op"] == "branch" && step["when"] == json!({"ref": "full"}))
        .unwrap()
        .clone();
    assert_eq!(
        full["then"],
        json!([{"op": "adjust", "resource": "mark", "amount": {"lit": 1}}])
    );
    assert_eq!(
        full["else"],
        json!([
            {
                "op": "branch",
                "when": {"ref": "success"},
                "then": [{"op": "adjust", "resource": "partial", "amount": {"lit": 1}}]
            }
        ])
    );
    assert_eq!(
        list(
            steps
                .rows()
                .iter()
                .filter(|step| step["op"] == "adjust")
                .map(|step| &step["resource"])
        ),
        json!([])
    );
    let zero = by_id(&doc["values"], "zero");
    assert_eq!(zero["initial"], 0);
    let rating = by_id(&doc["resources"], "rating");
    assert_eq!(rating["initial"], POOL);
    let profile = json!({
        "id": "fitd-fortune",
        "name": "Fortune roll",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "fortune");
    assert_eq!(stored["steps"][0]["when"], json!({"ref": "value.zero"}));
    assert_eq!(stored["steps"][0]["else"][0]["keep"], "highest");
    assert_eq!(stored["steps"][0]["else"][0]["keep_n"], 1);
    assert_eq!(
        stored["steps"][0]["else"][0]["count"],
        json!({"ref": "resource.rating"})
    );
    assert_eq!(stored["steps"][0]["then"][0]["keep"], "lowest");
    assert_eq!(stored["steps"][0]["then"][0]["count"], json!({"lit": 2}));
}

#[test]
fn a_miss_leaves_marks_a_partial_raises_partial_and_a_six_marks() {
    let under = run(
        &book("fitd_fortune", json!({"pool": 3})),
        "fortune",
        json!({}),
        json!({"force": {"die": [3, 2, 1]}, "actor": "ada"}),
    );
    assert_eq!(under["outputs"]["total"], 3);
    assert_eq!(under["outputs"]["margin"], -1);
    assert!(under["outputs"].off("success"));
    assert_eq!(under["outputs"]["mark"], 0);
    assert_eq!(under["outputs"]["partial"], 0);
    assert_eq!(*kept_by(&under, "ada", "rating"), 3);
    assert_eq!(*kept_by(&under, "ada", "stress"), 0);
    assert_eq!(*kept_by(&under, "ada", "mark"), 0);
    assert_eq!(*kept_by(&under, "ada", "partial"), 0);

    let mixed = run(
        &book("fitd_fortune", json!({"pool": 3})),
        "fortune",
        json!({}),
        json!({"force": {"die": [4, 2, 1]}, "actor": "ada"}),
    );
    assert_eq!(mixed["outputs"]["total"], 4);
    assert_eq!(mixed["outputs"]["margin"], 0);
    assert!(mixed["outputs"].on("success"));
    assert_eq!(mixed["outputs"]["mark"], 0);
    assert_eq!(mixed["outputs"]["partial"], 1);
    assert_eq!(*kept_by(&mixed, "ada", "rating"), 3);
    assert_eq!(*kept_by(&mixed, "ada", "stress"), 0);

    let made = run(
        &book("fitd_fortune", json!({"pool": 3})),
        "fortune",
        json!({}),
        json!({"force": {"die": [6, 1, 2]}, "actor": "ada"}),
    );
    assert_eq!(made["outputs"]["total"], 6);
    assert_eq!(made["outputs"]["margin"], 2);
    assert!(made["outputs"].on("success"));
    assert_eq!(made["outputs"]["mark"], 1);
    assert_eq!(made["outputs"]["partial"], 0);
    assert_eq!(*kept_by(&made, "ada", "rating"), 3);
    assert_eq!(*kept_by(&made, "ada", "stress"), 0);

    let zero_miss = run(
        &book("fitd_fortune", json!({"pool": 3, "zero": 1})),
        "fortune",
        json!({}),
        json!({"force": {"die": [3, 2]}, "actor": "ada"}),
    );
    assert_eq!(zero_miss["outputs"]["total"], 2);
    assert!(zero_miss["outputs"].off("success"));
    assert_eq!(zero_miss["outputs"]["mark"], 0);
    assert_eq!(zero_miss["outputs"]["partial"], 0);
    assert_eq!(*kept_by(&zero_miss, "ada", "stress"), 0);

    let zero_partial = run(
        &book("fitd_fortune", json!({"pool": 3, "zero": 1})),
        "fortune",
        json!({}),
        json!({"force": {"die": [5, 4]}, "actor": "ada"}),
    );
    assert_eq!(zero_partial["outputs"]["total"], 4);
    assert!(zero_partial["outputs"].on("success"));
    assert_eq!(zero_partial["outputs"]["mark"], 0);
    assert_eq!(zero_partial["outputs"]["partial"], 1);

    let zero_hit = run(
        &book("fitd_fortune", json!({"pool": 3, "zero": 1})),
        "fortune",
        json!({}),
        json!({"force": {"die": [6, 6]}, "actor": "ada"}),
    );
    assert_eq!(zero_hit["outputs"]["total"], 6);
    assert!(zero_hit["outputs"].on("success"));
    assert_eq!(zero_hit["outputs"]["mark"], 1);
    assert_eq!(zero_hit["outputs"]["partial"], 0);
}

fn open(shelf: &Shelf, campaign: &str, zero: i64) -> Table {
    let doc = book("fitd_fortune", json!({"pool": POOL, "zero": zero}));
    shelf.save(json!({
        "id": "fitd-fortune",
        "name": "Fortune roll",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Alley",
        "ruleset": "fitd-fortune",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party()
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_uses_the_authored_pool_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "fitd-fortune-rust", 0);
    let offer = engine.offer("ada", "fortune");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "rating"), POOL);
    assert_eq!(engine.value("bo", "rating"), POOL);
    assert_eq!(engine.value("ada", "stress"), ADA_STRESS);
    assert_eq!(engine.value("bo", "stress"), BO_STRESS);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "partial"), 0);
    assert_eq!(engine.value("bo", "partial"), 0);
    assert_eq!(engine.sheet("ada")["actions"][CHECK_ACTION], ADA_PROWL);
    assert_eq!(engine.sheet("bo")["actions"][CHECK_ACTION], BO_PROWL);
    assert_eq!(engine.sheet("ada")["actions"]["Hunt"], ADA_HUNT);
    assert_eq!(engine.sheet("bo")["actions"]["Hunt"], BO_HUNT);
    assert_eq!(engine.sheet("ada")["stress"], ADA_STRESS);
    assert_eq!(engine.sheet("bo")["stress"], BO_STRESS);

    // Seed 7's first three d6s are 3, 2, 4. Highest 4 is a partial.
    engine.roll_with(Dice::Seed(7));
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "fortune",
            json!({"target": "ada", "command_id": "fortune-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "rating"), POOL);

    let partial = engine.act("ada", "fortune", json!({"command_id": "fortune-partial"}));
    assert!(partial.on("hit"));
    assert_eq!(engine.thrown(), json!([3, 2, 4]));
    assert_eq!(engine.value("ada", "rating"), POOL);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "partial"), 1);
    assert_eq!(engine.value("ada", "stress"), ADA_STRESS);
    assert_eq!(engine.value("bo", "rating"), POOL);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "partial"), 0);
    assert_eq!(engine.value("bo", "stress"), BO_STRESS);
    assert_eq!(engine.sheet("ada")["stress"], ADA_STRESS);
    assert_eq!(engine.sheet("bo")["stress"], BO_STRESS);
    assert_eq!(engine.sheet("ada")["actions"]["Hunt"], ADA_HUNT);
    assert_eq!(engine.sheet("bo")["actions"][CHECK_ACTION], BO_PROWL);

    // The next three are 6, 1, 1. Highest 6 marks for Bo.
    let made = engine.act("bo", "fortune", json!({"command_id": "fortune-hit"}));
    assert!(made.on("hit"));
    assert_eq!(engine.thrown(), json!([3, 2, 4, 6, 1, 1]));
    assert_eq!(engine.value("bo", "rating"), POOL);
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(engine.value("bo", "partial"), 0);
    assert_eq!(engine.value("bo", "stress"), BO_STRESS);
    assert_eq!(engine.value("ada", "rating"), POOL);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "partial"), 1);
    assert_eq!(engine.value("ada", "stress"), ADA_STRESS);
    assert_eq!(engine.sheet("bo")["actions"]["Hunt"], BO_HUNT);
    assert_eq!(engine.sheet("ada")["actions"][CHECK_ACTION], ADA_PROWL);
    assert_eq!(engine.sheet("bo")["stress"], BO_STRESS);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 0);
    assert_eq!(restored.value("ada", "partial"), 1);
    assert_eq!(restored.value("ada", "rating"), POOL);
    assert_eq!(restored.value("ada", "stress"), ADA_STRESS);
    assert_eq!(restored.value("bo", "mark"), 1);
    assert_eq!(restored.value("bo", "partial"), 0);
    assert_eq!(restored.value("bo", "rating"), POOL);
    assert_eq!(restored.value("bo", "stress"), BO_STRESS);
}

#[test]
fn zero_dice_keeps_lowest_on_a_new_campaign() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "fitd-fortune-zero-rust", 1);
    assert_eq!(engine.value("ada", "rating"), POOL);
    engine.roll_with(Dice::Seed(7));
    // Seed 7's first two d6s are 3 then 2. Lowest 2 misses.
    let missed = engine.act("ada", "fortune", json!({"command_id": "fortune-zero-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(engine.thrown(), json!([3, 2]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "partial"), 0);
    assert_eq!(engine.value("ada", "stress"), ADA_STRESS);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "stress"), BO_STRESS);

    // Next two are 4, 6. Lowest 4 is a partial.
    let partial = engine.act(
        "ada",
        "fortune",
        json!({"command_id": "fortune-zero-partial"}),
    );
    assert!(partial.on("hit"));
    assert_eq!(engine.thrown(), json!([3, 2, 4, 6]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "partial"), 1);
    assert_eq!(engine.value("ada", "stress"), ADA_STRESS);
    assert_eq!(engine.value("bo", "partial"), 0);
}
