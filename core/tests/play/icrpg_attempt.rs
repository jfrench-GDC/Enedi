//! Roll 1d20, add this seat's own DEX, and meet the room target.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! A total at or over the target succeeds. A natural 20 succeeds even when the
//! total is still under. A miss leaves the mark and hit points alone. The other
//! seat's stat is not read. Hard and easy stay on the catalog. ICRPG stays a
//! Python builtin.

use serde_json::{json, Value};

use crate::books::*;
use crate::table::*;
use crate::written::*;

const ADA_DEX: i64 = 0;
const BO_DEX: i64 = 7;
const ADA_STR: i64 = 4;
const BO_STR: i64 = 1;

fn party(ada_dex: i64, bo_dex: i64, ada_str: i64, bo_str: i64) -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 10,
            "max_hp": 10,
            "stats": {"DEX": ada_dex, "STR": ada_str},
            "effort": {"Basic": 4, "Weapons": 6}
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 11,
            "max_hp": 11,
            "stats": {"DEX": bo_dex, "STR": bo_str},
            "effort": {"Basic": 4, "Weapons": 8}
        }
    ])
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_reuses_roll_sum_compare_and_a_critical_branch() {
    let doc = book("icrpg_attempt", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let steps = &by_id(&doc["procedures"], "attempt")["steps"];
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
    assert_eq!(steps[1]["value"]["of"][1], json!({"ref": "resource.stat"}));
    assert_eq!(steps[2]["op"], "compare");
    assert_eq!(steps[2]["right"], json!({"ref": "value.target"}));
    let critical = steps
        .rows()
        .iter()
        .find(|step| step["op"] == "branch" && step["when"] == json!({"ref": "critical"}))
        .unwrap()
        .clone();
    assert_eq!(
        list(critical["then"].rows().iter().map(|step| &step["op"])),
        json!(["set"])
    );
    assert_eq!(critical["then"][0]["name"], "success");
    assert_eq!(
        critical["then"][0]["value"],
        json!({"lit": true, "type": "boolean"})
    );
    assert!(!list(critical["then"].rows().iter().map(|step| &step["op"])).has("adjust"));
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
        "id": "icrpg-attempt",
        "name": "Attempt",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "attempt");
    assert_eq!(stored["steps"][0]["mode"], "sum");
    assert_eq!(stored["steps"][0]["count"], json!({"lit": 1}));
    assert_eq!(
        stored["steps"][1]["value"]["of"][1],
        json!({"ref": "resource.stat"})
    );
}

#[test]
fn a_miss_leaves_the_mark_and_a_natural_20_still_marks() {
    let under = run(
        &book("icrpg_attempt", json!({"target": 12, "stat": 0})),
        "attempt",
        json!({}),
        json!({"force": {"die": [11]}, "actor": "ada"}),
    );
    assert_eq!(under["outputs"]["total"], 11);
    assert_eq!(under["outputs"]["margin"], -1);
    assert!(under["outputs"].off("success"));
    assert_eq!(under["outputs"]["mark"], 0);
    assert_eq!(*kept_by(&under, "ada", "stat"), 0);
    assert_eq!(*kept_by(&under, "ada", "hp"), 10);
    assert_eq!(*kept_by(&under, "ada", "mark"), 0);

    let met = run(
        &book("icrpg_attempt", json!({"target": 12, "stat": 3})),
        "attempt",
        json!({}),
        json!({"force": {"die": [9]}, "actor": "ada"}),
    );
    assert_eq!(met["outputs"]["total"], 12);
    assert_eq!(met["outputs"]["margin"], 0);
    assert!(met["outputs"].on("success"));
    assert_eq!(met["outputs"]["mark"], 1);
    assert_eq!(*kept_by(&met, "ada", "stat"), 3);
    assert_eq!(*kept_by(&met, "ada", "hp"), 10);

    let crit = run(
        &book("icrpg_attempt", json!({"target": 18, "stat": 0})),
        "attempt",
        json!({}),
        json!({"force": {"die": [20]}, "actor": "ada"}),
    );
    assert_eq!(crit["outputs"]["total"], 20);
    assert_eq!(crit["outputs"]["margin"], 2);
    assert!(crit["outputs"].on("success"));
    assert_eq!(crit["outputs"]["mark"], 1);
    assert_eq!(*kept_by(&crit, "ada", "stat"), 0);
    assert_eq!(*kept_by(&crit, "ada", "hp"), 10);

    // Natural 20 with a total still under the target still marks.
    let under_crit = run(
        &book("icrpg_attempt", json!({"target": 25, "stat": 0})),
        "attempt",
        json!({}),
        json!({"force": {"die": [20]}, "actor": "ada"}),
    );
    assert_eq!(under_crit["outputs"]["total"], 20);
    assert_eq!(under_crit["outputs"]["margin"], -5);
    assert!(under_crit["outputs"].on("success"));
    assert_eq!(under_crit["outputs"]["mark"], 1);
    assert_eq!(*kept_by(&under_crit, "ada", "hp"), 10);
}

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book("icrpg_attempt", json!({}));
    shelf.save(json!({
        "id": "icrpg-attempt",
        "name": "Attempt",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Chamber",
        "ruleset": "icrpg-attempt",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party(ADA_DEX, BO_DEX, ADA_STR, BO_STR)
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_uses_one_seats_stat_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "icrpg-rust");
    let offer = engine.offer("ada", "attempt");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "stat"), ADA_DEX);
    assert_eq!(engine.value("bo", "stat"), BO_DEX);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["stats"][CHECK_STAT], ADA_DEX);
    assert_eq!(engine.sheet("bo")["stats"][CHECK_STAT], BO_DEX);
    assert_eq!(engine.sheet("ada")["stats"]["STR"], ADA_STR);
    assert_eq!(engine.sheet("bo")["stats"]["STR"], BO_STR);

    // Seed 7's first two d20s are 11 then 5.
    engine.roll_with(Dice::Seed(7));
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "attempt",
            json!({"target": "ada", "command_id": "attempt-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "stat"), BO_DEX);

    let missed = engine.act("ada", "attempt", json!({"command_id": "attempt-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(missed["roll"], 11);
    assert_eq!(list(engine.thrown().rows().iter()), json!([11]));
    assert_eq!(engine.value("ada", "stat"), ADA_DEX);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "stat"), BO_DEX);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 11);
    assert_eq!(engine.sheet("ada")["stats"]["STR"], ADA_STR);
    assert_eq!(engine.sheet("bo")["stats"][CHECK_STAT], BO_DEX);

    let tied = engine.act("bo", "attempt", json!({"command_id": "attempt-tie"}));
    assert!(tied.on("hit"));
    assert_eq!(tied["roll"], 5);
    assert_eq!(list(engine.thrown().rows().iter()), json!([11, 5]));
    assert_eq!(engine.value("bo", "stat"), BO_DEX);
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.value("ada", "stat"), ADA_DEX);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.sheet("bo")["stats"]["STR"], BO_STR);
    assert_eq!(engine.sheet("ada")["stats"][CHECK_STAT], ADA_DEX);
    assert_eq!(engine.sheet("bo")["hp"], 11);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 0);
    assert_eq!(restored.value("ada", "stat"), ADA_DEX);
    assert_eq!(restored.value("bo", "mark"), 1);
    assert_eq!(restored.value("bo", "stat"), BO_DEX);
    assert_eq!(restored.value("ada", "hp"), 10);
    assert_eq!(restored.value("bo", "hp"), 10);
}
