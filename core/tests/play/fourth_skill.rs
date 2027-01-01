//! Roll 1d20, add this seat's own bonus, and meet the DC.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! With degrees on, the margin labels critical (≥10), success (≥0), fail, and
//! critical-fail (≤-10). Success levels are critical and success. A seated miss
//! leaves the mark and hit points alone. The other seat's bonus is not read.
//! Attack without degrees stays on the catalog. Fourth stays a Python builtin.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

const ADA_BONUS: i64 = 0;
const BO_BONUS: i64 = 7;
const ADA_STR: i64 = 4;
const BO_STR: i64 = 1;
const CHECK_SKILL: &str = "Athletics";
const OTHER_SKILL: &str = "Melee";

fn party(ada_bonus: i64, bo_bonus: i64, ada_str: i64, bo_str: i64) -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 10,
            "max_hp": 10,
            "abilities": {"STR": ada_str, "WIS": ada_bonus},
            "skills": {(CHECK_SKILL): ada_bonus, (OTHER_SKILL): 6}
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 11,
            "max_hp": 11,
            "abilities": {"STR": bo_str, "WIS": bo_bonus},
            "skills": {(CHECK_SKILL): bo_bonus, (OTHER_SKILL): 2}
        }
    ])
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_reuses_roll_sum_compare_and_a_success_branch() {
    let doc = book("fourth_skill", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let steps = &by_id(&doc["procedures"], "skill")["steps"];
    assert_eq!(
        steps[0],
        json!({"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"})
    );
    assert_eq!(steps[1]["op"], "set");
    assert_eq!(steps[1]["name"], "total");
    assert_eq!(
        steps[1]["value"]["of"][0],
        json!({"read": "die", "reading": "sum"})
    );
    assert_eq!(
        steps[1]["value"]["of"][1],
        json!({"ref": "resource.modifier"})
    );
    assert_eq!(steps[2]["op"], "compare");
    assert_eq!(steps[2]["right"], json!({"ref": "value.target"}));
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
    let profile = json!({
        "id": "fourth-skill",
        "name": "Skill check",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "skill");
    assert_eq!(stored["steps"][0]["mode"], "sum");
    assert_eq!(stored["steps"][0]["count"], json!({"lit": 1}));
    assert_eq!(
        stored["steps"][1]["value"]["of"][1],
        json!({"ref": "resource.modifier"})
    );
}

#[test]
fn a_miss_leaves_the_mark_and_a_tie_marks() {
    let under = run(
        &book("fourth_skill", json!({"target": 12})),
        "skill",
        json!({}),
        json!({"force": {"die": [11]}, "actor": "ada"}),
    );
    assert_eq!(under["outputs"]["total"], 11);
    assert_eq!(under["outputs"]["margin"], -1);
    assert!(under["outputs"].off("success"));
    assert_eq!(under["outputs"]["mark"], 0);
    assert_eq!(*kept_by(&under, "ada", "modifier"), 0);
    assert_eq!(*kept_by(&under, "ada", "hp"), 10);
    assert_eq!(*kept_by(&under, "ada", "mark"), 0);

    let met = run(
        &book("fourth_skill", json!({"target": 12})),
        "skill",
        json!({}),
        json!({"force": {"die": [12]}, "actor": "ada"}),
    );
    // Document default modifier is 0, so 12 vs 12 ties.
    assert_eq!(met["outputs"]["total"], 12);
    assert_eq!(met["outputs"]["margin"], 0);
    assert!(met["outputs"].on("success"));
    assert_eq!(met["outputs"]["mark"], 1);
    assert_eq!(*kept_by(&met, "ada", "modifier"), 0);
    assert_eq!(*kept_by(&met, "ada", "hp"), 10);
}

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book("fourth_skill", json!({}));
    shelf.save(json!({
        "id": "fourth-skill",
        "name": "Skill check",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Chamber",
        "ruleset": "fourth-skill",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party(ADA_BONUS, BO_BONUS, ADA_STR, BO_STR)
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_uses_one_seats_bonus_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "fourth-rust");
    let offer = engine.offer("ada", "skill");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "modifier"), ADA_BONUS);
    assert_eq!(engine.value("bo", "modifier"), BO_BONUS);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["abilities"]["WIS"], ADA_BONUS);
    assert_eq!(engine.sheet("bo")["abilities"]["WIS"], BO_BONUS);
    assert_eq!(engine.sheet("ada")["abilities"]["STR"], ADA_STR);
    assert_eq!(engine.sheet("bo")["abilities"]["STR"], BO_STR);

    // Seed 7's first two d20s are 11 then 5.
    engine.roll_with(Dice::Seed(7));
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "skill",
            json!({"target": "ada", "command_id": "skill-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "modifier"), BO_BONUS);

    let missed = engine.act("ada", "skill", json!({"command_id": "skill-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(missed["roll"], 11);
    assert_eq!(list(engine.thrown().rows().iter()), json!([11]));
    assert_eq!(engine.value("ada", "modifier"), ADA_BONUS);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "modifier"), BO_BONUS);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 11);
    assert_eq!(engine.sheet("ada")["abilities"]["STR"], ADA_STR);
    assert_eq!(engine.sheet("bo")["abilities"]["WIS"], BO_BONUS);

    let tied = engine.act("bo", "skill", json!({"command_id": "skill-tie"}));
    assert!(tied.on("hit"));
    assert_eq!(tied["roll"], 5);
    assert_eq!(list(engine.thrown().rows().iter()), json!([11, 5]));
    assert_eq!(engine.value("bo", "modifier"), BO_BONUS);
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.value("ada", "modifier"), ADA_BONUS);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.sheet("bo")["abilities"]["STR"], BO_STR);
    assert_eq!(engine.sheet("ada")["abilities"]["WIS"], ADA_BONUS);
    assert_eq!(engine.sheet("bo")["hp"], 11);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 0);
    assert_eq!(restored.value("ada", "modifier"), ADA_BONUS);
    assert_eq!(restored.value("bo", "mark"), 1);
    assert_eq!(restored.value("bo", "modifier"), BO_BONUS);
    assert_eq!(restored.value("ada", "hp"), 10);
    assert_eq!(restored.value("bo", "hp"), 10);
}
