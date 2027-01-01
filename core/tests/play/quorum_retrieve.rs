//! Roll 1d6, add this seat's retrieve bonus, and meet the opacity.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! d6 + bonus ≥ opacity succeeds. Margin ≥ 3 is style on the catalog. A seated
//! miss leaves the mark and hit points alone. The other seat's bonus is not read.
//! Frame digest, recount_drift, consensus_sealed, win_predicate, and quorum_move
//! (including frame sealing) stay on the catalog. Quorum stays a Python builtin.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

// Seed 7's first two d6s are 3 then 2. Ada's composer bonus 0 misses 4.
// Bo's scout bonus 2 ties at 4.
const OPACITY: i64 = 4;
const ADA_BONUS: i64 = 0;
const BO_BONUS: i64 = 2;
const ADA_ROLE: &str = "composer";
const BO_ROLE: &str = "scout";

fn party(ada_role: &str, bo_role: &str) -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 10,
            "max_hp": 10,
            "role": ada_role,
            "abilities": {"STR": 1}
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 11,
            "max_hp": 11,
            "role": bo_role,
            "abilities": {"STR": 2}
        }
    ])
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_reuses_roll_sum_compare_and_a_success_branch() {
    let doc = book("quorum_retrieve", json!({"opacity": OPACITY}));
    assert_eq!(diagnose(&doc), json!([]));
    let steps = &by_id(&doc["procedures"], "retrieve")["steps"];
    assert_eq!(
        steps[0],
        json!({"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"})
    );
    assert_eq!(steps[1]["op"], "set");
    assert_eq!(steps[1]["name"], "total");
    assert_eq!(
        steps[1]["value"]["of"][0],
        json!({"read": "die", "reading": "sum"})
    );
    assert_eq!(steps[1]["value"]["of"][1], json!({"ref": "resource.bonus"}));
    assert_eq!(steps[2]["op"], "compare");
    assert_eq!(steps[2]["right"], json!({"ref": "value.opacity"}));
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
        "id": "quorum-retrieve",
        "name": "Retrieve",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "retrieve");
    assert_eq!(stored["steps"][0]["mode"], "sum");
    assert_eq!(stored["steps"][0]["sides"], 6);
    assert_eq!(
        stored["steps"][1]["value"]["of"][1],
        json!({"ref": "resource.bonus"})
    );
    assert_eq!(stored["steps"][2]["right"], json!({"ref": "value.opacity"}));
}

#[test]
fn a_miss_leaves_the_mark_and_a_tie_marks() {
    let under = run(
        &book("quorum_retrieve", json!({"opacity": 4, "bonus": 0})),
        "retrieve",
        json!({}),
        json!({"force": {"die": [3]}, "actor": "ada"}),
    );
    assert_eq!(under["outputs"]["total"], 3);
    assert!(under["outputs"].off("success"));
    assert_eq!(under["outputs"]["mark"], 0);
    assert_eq!(*kept_by(&under, "ada", "bonus"), 0);
    assert_eq!(*kept_by(&under, "ada", "hp"), 10);
    assert_eq!(*kept_by(&under, "ada", "mark"), 0);

    let met = run(
        &book("quorum_retrieve", json!({"opacity": 4, "bonus": 2})),
        "retrieve",
        json!({}),
        json!({"force": {"die": [2]}, "actor": "ada"}),
    );
    assert_eq!(met["outputs"]["total"], 4);
    assert!(met["outputs"].on("success"));
    assert_eq!(met["outputs"]["mark"], 1);
    assert_eq!(*kept_by(&met, "ada", "bonus"), 2);
    assert_eq!(*kept_by(&met, "ada", "hp"), 10);
}

fn open(shelf: &Shelf, campaign: &str, opacity: i64) -> Table {
    let doc = book("quorum_retrieve", json!({"opacity": opacity}));
    shelf.save(json!({
        "id": "quorum-retrieve",
        "name": "Retrieve",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Beacon",
        "ruleset": "quorum-retrieve",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party(ADA_ROLE, BO_ROLE)
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn the_compiler_adds_the_bonus_after_the_die() {
    let doc = book("quorum_retrieve", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let profile = json!({
        "id": "quorum-retrieve",
        "name": "Retrieve",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let imported = call("import_checks", json!([profile]));
    let steps = &by_id(&imported["draft"]["rules"]["procedures"], "retrieve")["steps"];
    assert_eq!(steps[0]["op"], "sum");
    assert_eq!(steps[1]["right"], json!({"read": "actor.resource.bonus"}));
    assert_eq!(steps[2]["right"], json!({"read": "settings.value.opacity"}));
    assert_eq!(steps[3]["op"], "pass");
    assert_eq!(
        steps[4]["pass"],
        json!([{"op": "adjust", "account": "actor.resource.mark", "delta": {"literal": 1}}])
    );
    assert_eq!(steps[4]["fail"], json!([]));
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "retrieve");
    assert_eq!(stored["steps"][0]["mode"], "sum");
    assert_eq!(stored["steps"][0]["sides"], 6);
    assert_eq!(
        stored["steps"][1]["value"]["of"][1],
        json!({"ref": "resource.bonus"})
    );
}

#[test]
fn a_new_campaign_uses_one_seats_bonus_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "quorum-rust", OPACITY);
    let offer = engine.offer("ada", "retrieve");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "bonus"), ADA_BONUS);
    assert_eq!(engine.value("bo", "bonus"), BO_BONUS);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["role"], ADA_ROLE);
    assert_eq!(engine.sheet("bo")["role"], BO_ROLE);

    // Seed 7's first two d6s are 3 then 2.
    engine.roll_with(Dice::Seed(7));
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "retrieve",
            json!({"target": "ada", "command_id": "retrieve-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "bonus"), BO_BONUS);

    let missed = engine.act("ada", "retrieve", json!({"command_id": "retrieve-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(missed["roll"], 3);
    assert_eq!(list(engine.thrown().rows().iter()), json!([3]));
    assert_eq!(engine.value("ada", "bonus"), ADA_BONUS);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "bonus"), BO_BONUS);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 11);
    assert_eq!(engine.sheet("ada")["role"], ADA_ROLE);
    assert_eq!(engine.sheet("bo")["role"], BO_ROLE);

    let tied = engine.act("bo", "retrieve", json!({"command_id": "retrieve-tie"}));
    assert!(tied.on("hit"));
    assert_eq!(tied["roll"], 2);
    assert_eq!(list(engine.thrown().rows().iter()), json!([3, 2]));
    assert_eq!(engine.value("bo", "bonus"), BO_BONUS);
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.value("ada", "bonus"), ADA_BONUS);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.sheet("bo")["role"], BO_ROLE);
    assert_eq!(engine.sheet("ada")["role"], ADA_ROLE);
    assert_eq!(engine.sheet("bo")["hp"], 11);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 0);
    assert_eq!(restored.value("ada", "bonus"), ADA_BONUS);
    assert_eq!(restored.value("bo", "mark"), 1);
    assert_eq!(restored.value("bo", "bonus"), BO_BONUS);
    assert_eq!(restored.value("ada", "hp"), 10);
    assert_eq!(restored.value("bo", "hp"), 10);
}
