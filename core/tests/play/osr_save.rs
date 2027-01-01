//! Roll a natural d20 at or over the save target.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! A face at or over that target succeeds. One point under misses and changes
//! nothing a miss must leave alone. The other seat is not read. OSR stays a
//! Python builtin. Torch, ration, and arrow counts, wandering, thief
//! percentages, and morale stay on the catalog.

use serde_json::json;

use crate::table::*;
use crate::written::*;

// Seed 7's first two d20s are 11 then 5. Ada meets 11. Bo is six under.
const TARGET: i64 = 11;
const ADA_DEATH: i64 = 11;
const BO_DEATH: i64 = 15;
const ADA_OTHER: i64 = 13;
const BO_OTHER: i64 = 14;

// The book itself, before a table plays it.

#[test]
fn the_procedure_reuses_roll_sum_and_compare() {
    let doc = book("osr_save", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let steps = &by_id(&doc["procedures"], "save")["steps"];
    assert_eq!(
        steps[0],
        json!({"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"})
    );
    assert_eq!(
        steps[1],
        json!({
            "op": "set",
            "name": "total",
            "type": "number",
            "value": {"read": "die", "reading": "sum"}
        })
    );
    assert_eq!(steps[2]["op"], "compare");
    assert!(!steps[2]["lower_wins"].truthy());
    assert_eq!(steps[2]["left"], json!({"ref": "total"}));
    assert_eq!(steps[2]["right"], json!({"ref": "value.target"}));
    assert_eq!(
        steps[3]["value"],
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
        "id": "osr-save",
        "name": "Save throw",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "save");
    assert_eq!(stored["steps"][0]["mode"], "sum");
    assert_eq!(stored["steps"][0]["count"], json!({"lit": 1}));
    assert_eq!(stored["steps"][0]["sides"], 20);
    assert!(!stored["steps"][2]["lower_wins"].truthy());
}

#[test]
fn a_tie_marks_and_one_under_leaves_the_mark() {
    let under = run(
        &book("osr_save", json!({"target": 12})),
        "save",
        json!({}),
        json!({"force": {"die": [11]}, "actor": "ada"}),
    );
    assert_eq!(under["outputs"]["total"], 11);
    assert!(under["outputs"].off("success"));
    assert_eq!(under["outputs"]["mark"], 0);
    assert_eq!(*kept_by(&under, "ada", "hp"), 10);
    assert_eq!(*kept_by(&under, "ada", "mark"), 0);

    let met = run(
        &book("osr_save", json!({"target": 12})),
        "save",
        json!({}),
        json!({"force": {"die": [12]}, "actor": "ada"}),
    );
    assert_eq!(met["outputs"]["total"], 12);
    assert!(met["outputs"].on("success"));
    assert_eq!(met["outputs"]["mark"], 1);
    assert_eq!(*kept_by(&met, "ada", "hp"), 10);
    assert_eq!(*kept_by(&met, "ada", "mark"), 1);

    let over = run(
        &book("osr_save", json!({"target": 12})),
        "save",
        json!({}),
        json!({"force": {"die": [13]}, "actor": "ada"}),
    );
    assert_eq!(over["outputs"]["total"], 13);
    assert!(over["outputs"].on("success"));
    assert_eq!(over["outputs"]["mark"], 1);
    assert_eq!(*kept_by(&over, "ada", "hp"), 10);
}

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book("osr_save", json!({"target": TARGET}));
    shelf.save(json!({
        "id": "osr-save",
        "name": "Save throw",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Crypt",
        "ruleset": "osr-save",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [
            {
                "id": "ada",
                "name": "Ada",
                "hp": 10,
                "stats": {"Death": ADA_DEATH, "Spells": ADA_OTHER},
                "skills": {"Open Locks": 20}
            },
            {
                "id": "bo",
                "name": "Bo",
                "hp": 9,
                "stats": {"Death": BO_DEATH, "Spells": BO_OTHER},
                "skills": {"Open Locks": 35}
            }
        ]
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn the_compiler_compares_the_natural_with_the_target() {
    let doc = book("osr_save", json!({"target": TARGET}));
    assert_eq!(diagnose(&doc), json!([]));
    let profile = json!({
        "id": "osr-save",
        "name": "Save throw",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let imported = call("import_checks", json!([profile]));
    let steps = &by_id(&imported["draft"]["rules"]["procedures"], "save")["steps"];
    assert_eq!(steps[0]["op"], "sum");
    assert_eq!(steps[0]["capture"], "die");
    assert_eq!(steps[1]["op"], "add");
    assert_eq!(steps[1]["right"], json!({"literal": 0}));
    assert_eq!(steps[1]["output"], "total");
    assert_eq!(steps[2]["op"], "margin");
    assert_eq!(steps[2]["left"], "total");
    assert_eq!(steps[2]["right"], json!({"read": "settings.value.target"}));
    assert_eq!(steps[3]["op"], "pass");
    assert_eq!(
        steps[4]["pass"],
        json!([{"op": "adjust", "account": "actor.resource.mark", "delta": {"literal": 1}}])
    );
    assert_eq!(steps[4]["fail"], json!([]));
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "save");
    assert_eq!(stored["steps"][0]["mode"], "sum");
    assert_eq!(stored["steps"][2]["right"], json!({"ref": "value.target"}));
}

#[test]
fn a_new_campaign_marks_one_seat_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "osr-rust");
    let offer = engine.offer("ada", "save");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 9);

    // Seed 7's first two d20s are 11 then 5.
    engine.roll_with(Dice::Seed(7));
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "save",
            json!({"target": "ada", "command_id": "save-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);

    let met = engine.act("ada", "save", json!({"command_id": "save-met"}));
    assert!(met.on("hit"));
    assert_eq!(met["roll"], 11);
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 9);
    assert_eq!(engine.sheet("ada")["stats"]["Spells"], ADA_OTHER);
    assert_eq!(engine.sheet("bo")["stats"]["Death"], BO_DEATH);
    assert_eq!(engine.sheet("ada")["skills"]["Open Locks"], 20);
    assert_eq!(engine.sheet("bo")["skills"]["Open Locks"], 35);

    let missed = engine.act("bo", "save", json!({"command_id": "save-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(missed["roll"], 5);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.sheet("bo")["stats"]["Spells"], BO_OTHER);
    assert_eq!(engine.sheet("ada")["stats"]["Death"], ADA_DEATH);
    assert_eq!(engine.sheet("bo")["hp"], 9);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 1);
    assert_eq!(restored.value("bo", "mark"), 0);
    assert_eq!(restored.value("ada", "hp"), 10);
    assert_eq!(restored.value("bo", "hp"), 10);
}
