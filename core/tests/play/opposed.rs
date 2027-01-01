//! Compare two percentile degrees.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Each seat rolls a percentile. The better degree wins. The same degree is a tie
//! and grants no win. A miss is not a success. The other investigator's sheet is
//! read only as the opposition. Call of Cthulhu and BRP stay Python builtins.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

// Seed 7's opposed pairs are 63 against 71, then 29 against 26, then 1 against 94.
// Ada at 40 fails 63 and succeeds a 1. Bo at 55 fails 71 and fails 94.
// 29 and 26 are both regular, so that pair is a tie even though the ratings differ.
const ADA_SHEET: i64 = 40;
const BO_SHEET: i64 = 55;

// The book itself, before a table plays it.

#[test]
fn the_procedure_reuses_roll_compare_and_a_branch_only_grants() {
    let doc = book("opposed", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let opposed_row = by_id(&doc["procedures"], "opposed");
    let rolls = list(
        opposed_row["steps"]
            .rows()
            .iter()
            .filter(|step| step["op"] == "roll"),
    );
    assert_eq!(
        list(rolls.rows().iter().map(|step| &step["as"])),
        json!(["ours_tens", "ours_units", "theirs_tens", "theirs_units"])
    );
    assert!(rolls.rows().iter().all(|step| step["zero"] == 10));
    let compared = opposed_row["steps"]
        .rows()
        .iter()
        .find(|step| step["op"] == "compare")
        .unwrap()
        .clone();
    assert_eq!(compared["left"], json!({"ref": "ours_degree"}));
    assert_eq!(compared["right"], json!({"ref": "theirs_degree"}));
    let grant = opposed_row["steps"]
        .rows()
        .iter()
        .find(|step| step["op"] == "branch" && step["when"] == json!({"ref": "success"}))
        .unwrap()
        .clone();
    assert_eq!(
        grant["then"],
        json!([{"op": "adjust", "resource": "won", "amount": {"lit": 1}}])
    );
    let profile = json!({
        "id": "opposed",
        "name": "Opposed",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "opposed");
    assert_eq!(stored["steps"][0]["op"], "roll");
    assert_eq!(stored["steps"][0]["zero"], 10);
}

fn skill(engine: &Table, actor: &str) -> Value {
    engine.sheet(actor)["skills"]["Spot Hidden"].clone()
}

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book("opposed", json!({}));
    shelf.save(json!({
        "id": "opposed",
        "name": "Opposed",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Cellar",
        "ruleset": "opposed",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [
            {"id": "ada", "name": "Ada", "hp": 10, "skills": {"Spot Hidden": ADA_SHEET}},
            {"id": "bo", "name": "Bo", "hp": 10, "skills": {"Spot Hidden": BO_SHEET}}
        ]
    });
    shelf.table(&scene, campaign, 7, Dice::Seed(7))
}

#[test]
fn a_new_campaign_compares_degrees_and_leaves_the_other_sheet() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "opposed-rust");
    let offer = engine.offer("ada", "opposed");
    assert_eq!(offer["target"], "other");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "spot"), ADA_SHEET);
    assert_eq!(engine.value("bo", "spot"), BO_SHEET);
    assert_eq!(engine.value("ada", "won"), 0);
    assert_eq!(engine.value("bo", "won"), 0);
    assert_eq!(skill(&engine, "ada"), ADA_SHEET);
    assert_eq!(skill(&engine, "bo"), BO_SHEET);

    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "ada",
            "opposed",
            json!({"target": "ada", "command_id": "opposed-self"}),
        )
    });
    assert!(aimed.to_lowercase().contains("another actor"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));

    let missing = denied(|| engine.act("ada", "opposed", json!({"command_id": "opposed-none"})));
    assert!(missing.to_lowercase().contains("no target"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));

    // 63 fails 40. 71 fails 55. The same degree grants nothing.
    let tied = engine.act(
        "ada",
        "opposed",
        json!({"target": "bo", "command_id": "opposed-tie"}),
    );
    assert!(tied.off("hit"));
    assert_eq!(list(engine.thrown().rows().iter()), json!([6, 3, 7, 1]));
    assert_eq!(engine.value("ada", "shown"), 63);
    assert_eq!(engine.value("ada", "won"), 0);
    assert_eq!(engine.value("ada", "spot"), ADA_SHEET);
    assert_eq!(engine.value("bo", "shown"), 0);
    assert_eq!(engine.value("bo", "won"), 0);
    assert_eq!(engine.value("bo", "spot"), BO_SHEET);
    assert_eq!(skill(&engine, "ada"), ADA_SHEET);
    assert_eq!(skill(&engine, "bo"), BO_SHEET);

    // Bo rolls 29, regular at 55. Ada's 26 is regular at 40.
    // The degrees match, so Bo's higher rating grants nothing.
    let again = engine.act(
        "bo",
        "opposed",
        json!({"target": "ada", "command_id": "opposed-again"}),
    );
    assert!(again.off("hit"));
    assert_eq!(engine.value("bo", "shown"), 29);
    assert_eq!(engine.value("bo", "won"), 0);
    assert_eq!(engine.value("bo", "spot"), BO_SHEET);
    assert_eq!(engine.value("ada", "shown"), 63);
    assert_eq!(engine.value("ada", "won"), 0);
    assert_eq!(engine.value("ada", "spot"), ADA_SHEET);
    assert_eq!(skill(&engine, "ada"), ADA_SHEET);
    assert_eq!(skill(&engine, "bo"), BO_SHEET);

    // 1 is a critical. 94 fails 55. The better degree wins.
    let won = engine.act(
        "ada",
        "opposed",
        json!({"target": "bo", "command_id": "opposed-win"}),
    );
    assert!(won.on("hit"));
    assert_eq!(
        list(json!(engine.thrown().rows()[8..]).rows().iter()),
        json!([10, 1, 9, 4])
    );
    assert_eq!(engine.value("ada", "shown"), 1);
    assert_eq!(engine.value("ada", "won"), 1);
    assert_eq!(engine.value("ada", "spot"), ADA_SHEET);
    assert_eq!(engine.value("bo", "shown"), 29);
    assert_eq!(engine.value("bo", "won"), 0);
    assert_eq!(engine.value("bo", "spot"), BO_SHEET);
    assert_eq!(skill(&engine, "ada"), ADA_SHEET);
    assert_eq!(skill(&engine, "bo"), BO_SHEET);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "shown"), 1);
    assert_eq!(restored.value("ada", "won"), 1);
    assert_eq!(restored.value("bo", "shown"), 29);
    assert_eq!(restored.value("bo", "won"), 0);
    assert_eq!(restored.value("ada", "spot"), ADA_SHEET);
    assert_eq!(restored.value("bo", "spot"), BO_SHEET);
    assert_eq!(skill(&restored, "ada"), ADA_SHEET);
    assert_eq!(skill(&restored, "bo"), BO_SHEET);
}
