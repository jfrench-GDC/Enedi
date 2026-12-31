//! Roll this seat's resistance dice, keep the highest, and take the stress.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Stress rises by max(0, 6 - kept). A six costs nothing. Resist always marks
//! the pass. A catalog resistance writes that cost onto the acting sheet. The
//! other seat's stress stays put. A refused resistance leaves both sheets
//! unchanged. FitD stays a Python builtin.

use serde_json::{json, Value};

use crate::books::*;
use crate::table::*;
use crate::written::*;

// Seed 7's first d6s are 3, 2, then 4, 6, 1. Ada's Prowl 2 keeps 3 and takes
// three stress. Bo's Prowl 3 keeps 6 and takes none. Hunt stays unread.
const ADA_PROWL: i64 = 2;
const BO_PROWL: i64 = 3;
const ADA_HUNT: i64 = 1;
const BO_HUNT: i64 = 0;
const ADA_STRESS: i64 = 1;
const BO_STRESS: i64 = 2;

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
fn the_procedure_reuses_roll_keep_highest_and_stress_delta() {
    let doc = book("fitd_resist", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let steps = &by_id(&doc["procedures"], "resist")["steps"];
    assert_eq!(
        steps[0],
        json!({
            "op": "roll",
            "as": "die",
            "count": {"ref": "resource.rating"},
            "sides": 6,
            "mode": "sum",
            "keep": "highest",
            "keep_n": 1
        })
    );
    assert_eq!(steps[1]["op"], "set");
    assert_eq!(steps[1]["name"], "kept");
    assert_eq!(steps[1]["value"], json!({"read": "die", "reading": "sum"}));
    assert_eq!(steps[2]["name"], "stress_delta");
    assert_eq!(
        steps[2]["value"],
        json!({
            "calc": "max",
            "of": [{"lit": 0}, {"calc": "sub", "of": [{"lit": 6}, {"ref": "kept"}]}]
        })
    );
    let adjusts = list(steps.rows().iter().filter(|step| step["op"] == "adjust"));
    assert_eq!(
        adjusts[0],
        json!({"op": "adjust", "resource": "stress", "amount": {"ref": "stress_delta"}})
    );
    assert_eq!(
        adjusts[1],
        json!({"op": "adjust", "resource": "mark", "amount": {"lit": 1}})
    );
    let success = steps
        .rows()
        .iter()
        .find(|step| step["name"] == "success")
        .unwrap()
        .clone();
    assert_eq!(success["value"], json!({"lit": true, "type": "boolean"}));
    let rating = by_id(&doc["resources"], "rating");
    assert_eq!(rating["initial"], 2);
    assert!(rating["initial"].n() >= 1);
    let profile = json!({
        "id": "fitd-resist",
        "name": "Resistance roll",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "resist");
    assert_eq!(stored["steps"][0]["mode"], "sum");
    assert_eq!(stored["steps"][0]["keep"], "highest");
    assert_eq!(stored["steps"][0]["keep_n"], 1);
    assert_eq!(
        stored["steps"][0]["count"],
        json!({"ref": "resource.rating"})
    );
}

#[test]
fn a_kept_face_raises_stress_a_six_costs_nothing_and_always_passes() {
    let under = run(
        &book("fitd_resist", json!({"rating": 2, "stress": 1})),
        "resist",
        json!({}),
        json!({"force": {"die": [3, 2]}, "actor": "ada"}),
    );
    assert_eq!(under["outputs"]["kept"], 3);
    assert_eq!(under["outputs"]["stress_delta"], 3);
    assert!(under["outputs"].on("success"));
    assert_eq!(under["outputs"]["mark"], 1);
    assert_eq!(under["outputs"]["stress"], 4);
    assert_eq!(*kept_by(&under, "ada", "rating"), 2);
    assert_eq!(*kept_by(&under, "ada", "stress"), 4);
    assert_eq!(*kept_by(&under, "ada", "mark"), 1);

    let free = run(
        &book("fitd_resist", json!({"rating": 2, "stress": 1})),
        "resist",
        json!({}),
        json!({"force": {"die": [6, 1]}, "actor": "ada"}),
    );
    assert_eq!(free["outputs"]["kept"], 6);
    assert_eq!(free["outputs"]["stress_delta"], 0);
    assert!(free["outputs"].on("success"));
    assert_eq!(free["outputs"]["mark"], 1);
    assert_eq!(free["outputs"]["stress"], 1);
    assert_eq!(*kept_by(&free, "ada", "stress"), 1);

    let mid = run(
        &book("fitd_resist", json!({"rating": 2, "stress": 2})),
        "resist",
        json!({}),
        json!({"force": {"die": [4, 2]}, "actor": "ada"}),
    );
    assert_eq!(mid["outputs"]["kept"], 4);
    assert_eq!(mid["outputs"]["stress_delta"], 2);
    assert!(mid["outputs"].on("success"));
    assert_eq!(mid["outputs"]["stress"], 4);
    assert_eq!(*kept_by(&mid, "ada", "stress"), 4);

    // Stress that would pass the track max clamps at max; trauma stays catalog.
    let capped = run(
        &book("fitd_resist", json!({"rating": 1, "stress": 8})),
        "resist",
        json!({}),
        json!({"force": {"die": [1]}, "actor": "ada"}),
    );
    assert_eq!(capped["outputs"]["kept"], 1);
    assert_eq!(capped["outputs"]["stress_delta"], 5);
    assert_eq!(capped["outputs"]["stress"], 9);
    assert_eq!(*kept_by(&capped, "ada", "stress"), 9);
}

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book("fitd_resist", json!({}));
    shelf.save(json!({
        "id": "fitd-resist",
        "name": "Resistance roll",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Alley",
        "ruleset": "fitd-resist",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party()
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_takes_one_seats_stress_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "fitd-resist-rust");
    let offer = engine.offer("ada", "resist");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "rating"), ADA_PROWL);
    assert_eq!(engine.value("bo", "rating"), BO_PROWL);
    assert_eq!(engine.value("ada", "stress"), ADA_STRESS);
    assert_eq!(engine.value("bo", "stress"), BO_STRESS);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.sheet("ada")["actions"][CHECK_ACTION], ADA_PROWL);
    assert_eq!(engine.sheet("bo")["actions"][CHECK_ACTION], BO_PROWL);
    assert_eq!(engine.sheet("ada")["actions"]["Hunt"], ADA_HUNT);
    assert_eq!(engine.sheet("bo")["actions"]["Hunt"], BO_HUNT);
    assert_eq!(engine.sheet("ada")["stress"], ADA_STRESS);
    assert_eq!(engine.sheet("bo")["stress"], BO_STRESS);

    // Seed 7's first two d6s are 3 then 2. Highest 3 costs three stress.
    engine.roll_with(Dice::Seed(7));
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "resist",
            json!({"target": "ada", "command_id": "resist-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "rating"), BO_PROWL);

    let taken = engine.act("ada", "resist", json!({"command_id": "resist-cost"}));
    assert!(taken.on("hit"));
    assert_eq!(engine.thrown(), json!([3, 2]));
    assert_eq!(engine.value("ada", "rating"), ADA_PROWL);
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("ada", "stress"), ADA_STRESS + 3);
    assert_eq!(engine.value("bo", "rating"), BO_PROWL);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "stress"), BO_STRESS);
    assert_eq!(engine.sheet("ada")["stress"], ADA_STRESS);
    assert_eq!(engine.sheet("bo")["stress"], BO_STRESS);
    assert_eq!(engine.sheet("ada")["actions"]["Hunt"], ADA_HUNT);
    assert_eq!(engine.sheet("bo")["actions"][CHECK_ACTION], BO_PROWL);

    // The next three are 4, 6, 1. Highest 6 costs nothing for Bo.
    let free = engine.act("bo", "resist", json!({"command_id": "resist-free"}));
    assert!(free.on("hit"));
    assert_eq!(engine.thrown(), json!([3, 2, 4, 6, 1]));
    assert_eq!(engine.value("bo", "rating"), BO_PROWL);
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(engine.value("bo", "stress"), BO_STRESS);
    assert_eq!(engine.value("ada", "rating"), ADA_PROWL);
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("ada", "stress"), ADA_STRESS + 3);
    assert_eq!(engine.sheet("bo")["actions"]["Hunt"], BO_HUNT);
    assert_eq!(engine.sheet("ada")["actions"][CHECK_ACTION], ADA_PROWL);
    assert_eq!(engine.sheet("bo")["stress"], BO_STRESS);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 1);
    assert_eq!(restored.value("ada", "rating"), ADA_PROWL);
    assert_eq!(restored.value("ada", "stress"), ADA_STRESS + 3);
    assert_eq!(restored.value("bo", "mark"), 1);
    assert_eq!(restored.value("bo", "rating"), BO_PROWL);
    assert_eq!(restored.value("bo", "stress"), BO_STRESS);
}
