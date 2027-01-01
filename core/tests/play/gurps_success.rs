//! Roll 3d6 at or under the acting seat's own skill.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! A total at or under that skill succeeds. One point over misses and changes
//! nothing a miss must leave alone. A total of 18 misses even when the skill
//! is 18 or higher. A 17 that is still at or under the skill succeeds. The
//! other seat's skill is not read. GURPS stays a Python builtin.

use serde_json::{json, Value};

use crate::books::*;
use crate::table::*;
use crate::written::*;

// Seed 7's first two 3d6 totals are 9 then 8. Ada meets 9. Bo is one over 7.
const ADA_SKILL: i64 = 9;
const BO_SKILL: i64 = 7;
const ADA_OTHER: i64 = 20;
const BO_OTHER: i64 = 4;

fn party(ada_skill: i64, bo_skill: i64, ada_other: i64, bo_other: i64) -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 10,
            "fp": 10,
            "skills": {(CHECK_SKILL): ada_skill, "Stealth": ada_other},
            "attributes": {"DX": 16, "ST": 10},
            "stats": {"FP": 10, "Dodge": 8}
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 11,
            "fp": 7,
            "skills": {(CHECK_SKILL): bo_skill, "Stealth": bo_other},
            "attributes": {"DX": 6, "ST": 12},
            "stats": {"FP": 7, "Dodge": 9}
        }
    ])
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_reuses_roll_sum_and_compare() {
    let doc = book("success_roll", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let steps = &by_id(&doc["procedures"], "success")["steps"];
    assert_eq!(
        steps[0],
        json!({"op": "roll", "as": "die", "count": {"lit": 3}, "sides": 6, "mode": "sum"})
    );
    assert_eq!(steps[2]["op"], "compare");
    assert!(steps[2].on("lower_wins"));
    assert_eq!(steps[2]["right"], json!({"ref": "resource.skill"}));
    let eighteen = steps
        .rows()
        .iter()
        .find(|step| step["op"] == "branch" && step["when"] == json!({"ref": "eighteen"}))
        .unwrap()
        .clone();
    assert_eq!(
        list(eighteen["then"].rows().iter().map(|step| &step["op"])),
        json!(["set"])
    );
    assert!(!list(eighteen["then"].rows().iter().map(|step| &step["op"])).has("adjust"));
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
    let adjusted = list(
        steps
            .rows()
            .iter()
            .filter(|step| step["op"] == "adjust")
            .map(|step| &step["resource"]),
    );
    assert_eq!(adjusted, json!([]));
    let profile = json!({
        "id": "gurps-success",
        "name": "Success roll",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "success");
    assert_eq!(stored["steps"][0]["mode"], "sum");
    assert_eq!(stored["steps"][0]["count"], json!({"lit": 3}));
    assert!(stored["steps"][2].on("lower_wins"));
}

#[test]
fn one_over_leaves_the_mark_and_eighteen_still_misses() {
    let over = run(
        &book("success_roll", json!({"skill": 14})),
        "success",
        json!({}),
        json!({"force": {"die": [5, 5, 5]}, "actor": "ada"}),
    );
    assert_eq!(over["outputs"]["total"], 15);
    assert_eq!(over["outputs"]["margin"], -1);
    assert!(over["outputs"].off("success"));
    assert_eq!(over["outputs"]["mark"], 0);
    assert_eq!(*kept_by(&over, "ada", "skill"), 14);
    assert_eq!(*kept_by(&over, "ada", "hp"), 10);
    assert_eq!(*kept_by(&over, "ada", "fp"), 10);
    assert_eq!(*kept_by(&over, "ada", "mark"), 0);

    let met = run(
        &book("success_roll", json!({"skill": 14})),
        "success",
        json!({}),
        json!({"force": {"die": [4, 5, 5]}, "actor": "ada"}),
    );
    assert_eq!(met["outputs"]["total"], 14);
    assert_eq!(met["outputs"]["margin"], 0);
    assert!(met["outputs"].on("success"));
    assert_eq!(met["outputs"]["mark"], 1);
    assert_eq!(*kept_by(&met, "ada", "hp"), 10);
    assert_eq!(*kept_by(&met, "ada", "fp"), 10);
    assert_eq!(*kept_by(&met, "ada", "skill"), 14);

    let crashed = run(
        &book("success_roll", json!({"skill": 18})),
        "success",
        json!({}),
        json!({"force": {"die": [6, 6, 6]}, "actor": "ada"}),
    );
    assert_eq!(crashed["outputs"]["total"], 18);
    assert_eq!(crashed["outputs"]["margin"], 0);
    assert!(crashed["outputs"].off("success"));
    assert_eq!(crashed["outputs"]["mark"], 0);
    assert_eq!(*kept_by(&crashed, "ada", "skill"), 18);
    assert_eq!(*kept_by(&crashed, "ada", "hp"), 10);
    assert_eq!(*kept_by(&crashed, "ada", "fp"), 10);

    let still = run(
        &book("success_roll", json!({"skill": 17})),
        "success",
        json!({}),
        json!({"force": {"die": [6, 6, 5]}, "actor": "ada"}),
    );
    assert_eq!(still["outputs"]["total"], 17);
    assert_eq!(still["outputs"]["margin"], 0);
    assert!(still["outputs"].on("success"));
    assert_eq!(still["outputs"]["mark"], 1);
    assert_eq!(*kept_by(&still, "ada", "hp"), 10);
    assert_eq!(*kept_by(&still, "ada", "fp"), 10);
}

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book("success_roll", json!({}));
    shelf.save(json!({
        "id": "gurps-success",
        "name": "Success roll",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Range",
        "ruleset": "gurps-success",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party(ADA_SKILL, BO_SKILL, ADA_OTHER, BO_OTHER)
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_uses_one_seats_skill_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "gurps-rust");
    let offer = engine.offer("ada", "success");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "skill"), ADA_SKILL);
    assert_eq!(engine.value("bo", "skill"), BO_SKILL);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.value("ada", "fp"), 10);
    assert_eq!(engine.value("bo", "fp"), 10);
    assert_eq!(engine.sheet("ada")["skills"][CHECK_SKILL], ADA_SKILL);
    assert_eq!(engine.sheet("bo")["skills"][CHECK_SKILL], BO_SKILL);
    assert_eq!(engine.sheet("ada")["skills"]["Stealth"], ADA_OTHER);
    assert_eq!(engine.sheet("bo")["skills"]["Stealth"], BO_OTHER);

    // Seed 7's first two 3d6 totals are 9 then 8.
    engine.roll_with(Dice::Seed(7));
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "success",
            json!({"target": "ada", "command_id": "success-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "skill"), BO_SKILL);

    let met = engine.act("ada", "success", json!({"command_id": "success-met"}));
    assert!(met.on("hit"));
    assert_eq!(met["roll"], 9);
    assert_eq!(list(engine.thrown().rows().iter()), json!([3, 2, 4]));
    assert_eq!(engine.value("ada", "skill"), ADA_SKILL);
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("ada", "fp"), 10);
    assert_eq!(engine.value("bo", "skill"), BO_SKILL);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.value("bo", "fp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 11);
    assert_eq!(engine.sheet("ada")["fp"], 10);
    assert_eq!(engine.sheet("bo")["fp"], 7);
    assert_eq!(engine.sheet("ada")["skills"]["Stealth"], ADA_OTHER);
    assert_eq!(engine.sheet("bo")["skills"][CHECK_SKILL], BO_SKILL);
    assert_eq!(engine.sheet("ada")["attributes"]["DX"], 16);

    let missed = engine.act("bo", "success", json!({"command_id": "success-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(missed["roll"], 8);
    assert_eq!(
        list(engine.thrown().rows().iter()),
        json!([3, 2, 4, 6, 1, 1])
    );
    assert_eq!(engine.value("bo", "skill"), BO_SKILL);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.value("bo", "fp"), 10);
    assert_eq!(engine.value("ada", "skill"), ADA_SKILL);
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("ada", "fp"), 10);
    assert_eq!(engine.sheet("bo")["skills"]["Stealth"], BO_OTHER);
    assert_eq!(engine.sheet("ada")["skills"][CHECK_SKILL], ADA_SKILL);
    assert_eq!(engine.sheet("bo")["hp"], 11);
    assert_eq!(engine.sheet("bo")["fp"], 7);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 1);
    assert_eq!(restored.value("ada", "skill"), ADA_SKILL);
    assert_eq!(restored.value("bo", "mark"), 0);
    assert_eq!(restored.value("bo", "skill"), BO_SKILL);
    assert_eq!(restored.value("ada", "hp"), 10);
    assert_eq!(restored.value("bo", "hp"), 10);
    assert_eq!(restored.value("ada", "fp"), 10);
    assert_eq!(restored.value("bo", "fp"), 10);
}
