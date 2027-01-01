//! Roll two d20s and keep one before adding this seat's modifier.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Advantage keeps the higher die. Disadvantage keeps the lower one. A tie meets
//! the difficulty. One point under leaves the sheet and the other character
//! alone. Fifth stays a Python builtin.

use serde_json::json;

use crate::table::*;
use crate::written::*;

// Seed 7's first advantage is 11 and 5. Wisdom 4 ties 15. The other seat's
// Wisdom is 1, which would miss that same roll. The next advantage is 13 and
// 2, so Wisdom 1 is one under 15 and Wisdom 4 would pass.
const TARGET: i64 = 15;
const ADA_WIS: i64 = 4;
const BO_WIS: i64 = 1;
const ADA_STR: i64 = 9;
const BO_STR: i64 = 8;

// The book itself, before a table plays it.

#[test]
fn the_procedure_reuses_the_check_and_keep() {
    let doc = book("advantage", json!({"target": TARGET}));
    assert_eq!(diagnose(&doc), json!([]));
    let advantage = by_id(&doc["procedures"], "advantage");
    let disadvantage = by_id(&doc["procedures"], "disadvantage");
    assert_eq!(advantage["steps"][0]["keep"], "highest");
    assert_eq!(advantage["steps"][0]["count"], json!({"lit": 2}));
    assert_eq!(advantage["steps"][0]["sides"], 20);
    assert_eq!(advantage["steps"][0]["mode"], "sum");
    assert_eq!(disadvantage["steps"][0]["keep"], "lowest");
    assert_eq!(disadvantage["steps"][0]["keep_n"], 1);
    let grant = advantage["steps"]
        .rows()
        .iter()
        .find(|step| step["op"] == "branch" && step["when"] == json!({"ref": "success"}))
        .unwrap()
        .clone();
    assert_eq!(
        list(grant["then"].rows().iter().map(|step| &step["op"])),
        json!(["adjust"])
    );
    assert!(!grant.has("else"));
    let profile = json!({
        "id": "advantage",
        "name": "Advantage",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "advantage");
    assert_eq!(stored["steps"][0]["op"], "roll");
    assert_eq!(stored["steps"][0]["keep"], "highest");
    assert_eq!(
        stored["steps"][1]["value"]["of"][1],
        json!({"ref": "resource.modifier"})
    );

    let plain = book("advantage", json!({"target": 12}));
    let tied = run(
        &plain,
        "advantage",
        json!({}),
        json!({"force": {"die": [12, 3]}, "actor": "ada"}),
    );
    assert_eq!(tied["outputs"]["total"], 12);
    assert!(tied["outputs"].on("success"));
    assert_eq!(tied["outputs"]["mark"], 1);
    let missed = run(
        &plain,
        "advantage",
        json!({}),
        json!({"force": {"die": [11, 5]}, "actor": "ada"}),
    );
    assert_eq!(missed["outputs"]["total"], 11);
    assert!(missed["outputs"].off("success"));
    assert_eq!(missed["outputs"]["mark"], 0);
    let low = run(
        &plain,
        "disadvantage",
        json!({}),
        json!({"force": {"die": [18, 5]}, "actor": "ada"}),
    );
    assert_eq!(low["outputs"]["total"], 5);
    assert!(low["outputs"].off("success"));
    assert_eq!(low["outputs"]["mark"], 0);
    let over = run(
        &plain,
        "advantage",
        json!({}),
        json!({"force": {"die": [4, 13]}, "actor": "ada"}),
    );
    assert_eq!(over["outputs"]["total"], 13);
    assert!(over["outputs"].on("success"));
}

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book("advantage", json!({"target": TARGET}));
    shelf.save(json!({
        "id": "advantage",
        "name": "Advantage",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Hall",
        "ruleset": "advantage",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [
            {"id": "ada", "name": "Ada", "hp": 10, "abilities": {"STR": ADA_STR, "WIS": ADA_WIS}},
            {"id": "bo", "name": "Bo", "hp": 10, "abilities": {"STR": BO_STR, "WIS": BO_WIS}}
        ]
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn a_new_campaign_keeps_the_higher_die_and_leaves_the_other_seat() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "advantage-rust");
    let offer = engine.offer("ada", "advantage");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert!(engine.offer("ada", "disadvantage").off("blocked"));
    assert_eq!(engine.value("ada", "modifier"), ADA_WIS);
    assert_eq!(engine.value("bo", "modifier"), BO_WIS);
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["abilities"]["STR"], ADA_STR);
    assert_eq!(engine.sheet("bo")["abilities"]["WIS"], BO_WIS);

    // Seed 7's first eight d20s are 11, 5, 13, 2, 3, 18, 4, 12.
    engine.roll_with(Dice::Seed(7));
    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "advantage",
            json!({"target": "ada", "command_id": "advantage-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "modifier"), BO_WIS);

    // 11 and 5 keep 11. 11 + 4 ties 15. Bo's 1 would miss, and 5 would miss.
    let tied = engine.act("ada", "advantage", json!({"command_id": "advantage-tie"}));
    assert!(tied.on("hit"));
    assert_eq!(engine.thrown(), json!([11, 5]));
    assert_eq!(engine.value("ada", "modifier"), ADA_WIS);
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "modifier"), BO_WIS);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("ada")["abilities"]["STR"], ADA_STR);
    assert_eq!(engine.sheet("bo")["abilities"]["STR"], BO_STR);

    // 13 and 2 keep 13. 13 + 1 is one under 15. Adding both dice, or
    // Ada's 4, would pass. The miss leaves the mark and the hit points.
    let missed = engine.act("bo", "advantage", json!({"command_id": "advantage-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(engine.thrown(), json!([11, 5, 13, 2]));
    assert_eq!(engine.value("bo", "modifier"), BO_WIS);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.value("ada", "modifier"), ADA_WIS);
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.sheet("bo")["abilities"]["WIS"], BO_WIS);
    assert_eq!(engine.sheet("ada")["hp"], 10);

    // 3 and 18 keep 3. 3 + 4 misses. Keeping 18 would mark another pass.
    let low = engine.act(
        "ada",
        "disadvantage",
        json!({"command_id": "disadvantage-miss"}),
    );
    assert!(low.off("hit"));
    assert_eq!(engine.thrown(), json!([11, 5, 13, 2, 3, 18]));
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "modifier"), BO_WIS);

    // 4 and 12 keep 12. 12 + 4 is over 15. Keeping 4 would miss.
    let over = engine.act("ada", "advantage", json!({"command_id": "advantage-over"}));
    assert!(over.on("hit"));
    assert_eq!(engine.thrown(), json!([11, 5, 13, 2, 3, 18, 4, 12]));
    assert_eq!(engine.value("ada", "mark"), 2);
    assert_eq!(engine.value("ada", "modifier"), ADA_WIS);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(engine.value("bo", "modifier"), BO_WIS);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(engine.sheet("bo")["abilities"]["WIS"], BO_WIS);
    assert_eq!(engine.sheet("ada")["abilities"]["STR"], ADA_STR);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "mark"), 2);
    assert_eq!(restored.value("ada", "modifier"), ADA_WIS);
    assert_eq!(restored.value("ada", "hp"), 10);
    assert_eq!(restored.value("bo", "mark"), 0);
    assert_eq!(restored.value("bo", "modifier"), BO_WIS);
    assert_eq!(restored.value("bo", "hp"), 10);
    assert_eq!(restored.sheet("ada")["abilities"]["STR"], ADA_STR);
    assert_eq!(restored.sheet("bo")["abilities"]["WIS"], BO_WIS);
}
