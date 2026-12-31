//! Roll under a rating with one bonus die.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! A bonus die rolls two tens dice and keeps the lower digit. A d10 face of 10
//! is that digit's zero. A miss does not succeed, and the other investigator's
//! sheet is not read. Call of Cthulhu and BRP stay Python builtins.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

// The seated rating. Seed 7's first bonus is 37, so this misses. The other
// seat's sheet is 15 or 95, which would decide the same rolls differently.
const SPOT: i64 = 25;
const ADA_SHEET: i64 = 15;
const BO_SHEET: i64 = 95;

// The book itself, before a table plays it.

#[test]
fn the_procedure_reuses_roll_keep_and_a_branch_only_grants() {
    let doc = book("bonus_die", json!({"spot": SPOT}));
    assert_eq!(diagnose(&doc), json!([]));
    let bonus = by_id(&doc["procedures"], "bonus_die");
    let penalty = by_id(&doc["procedures"], "penalty_die");
    assert_eq!(bonus["steps"][0]["keep"], "lowest");
    assert_eq!(bonus["steps"][0]["count"], json!({"lit": 2}));
    assert_eq!(bonus["steps"][0]["zero"], 10);
    assert_eq!(bonus["steps"][1]["as"], "units");
    assert_eq!(penalty["steps"][0]["keep"], "highest");
    assert_eq!(penalty["steps"][0]["zero"], 10);
    let grant = bonus["steps"]
        .rows()
        .iter()
        .find(|step| step["op"] == "branch" && step["when"] == json!({"ref": "success"}))
        .unwrap()
        .clone();
    assert_eq!(
        list(grant["then"].rows().iter().map(|step| &step["op"])),
        json!(["adjust"])
    );
    let profile = json!({
        "id": "bonus-die",
        "name": "Bonus die",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "bonus_die");
    assert_eq!(stored["steps"][0]["op"], "roll");
    assert_eq!(stored["steps"][0]["keep"], "lowest");
}

#[test]
fn keep_without_a_zero_face_still_treats_ten_as_ten() {
    let plain = document(
        json!([construct(
            "play",
            "Play",
            json!([
                {
                    "op": "roll",
                    "as": "die",
                    "count": {"lit": 2},
                    "sides": 10,
                    "keep": "lowest",
                    "mode": "sum"
                },
                {
                    "op": "set",
                    "name": "total",
                    "type": "number",
                    "value": {"read": "die", "reading": "sum"}
                }
            ]),
            json!({"outputs": [{"name": "total", "type": "number"}]})
        )]),
        json!({}),
    );
    let kept = run(
        &plain,
        "play",
        json!({}),
        json!({"force": {"die": [10, 4]}}),
    );
    assert_eq!(kept["outputs"]["total"], 4);
}

#[test]
fn the_zero_face_is_kept_when_it_helps_and_a_hundred_misses() {
    let doc = book("bonus_die", json!({"spot": SPOT}));
    let helped = run(
        &doc,
        "bonus_die",
        json!({}),
        json!({"force": {"tens": [10, 4], "units": [6]}, "actor": "ada"}),
    );
    assert_eq!(helped["outputs"]["total"], 6);
    assert!(helped["outputs"].on("success"));
    assert_eq!(helped["outputs"]["found"], 1);
    let blank = run(
        &doc,
        "bonus_die",
        json!({}),
        json!({"force": {"tens": [10, 10], "units": [10]}, "actor": "ada"}),
    );
    assert_eq!(blank["outputs"]["total"], 100);
    assert!(blank["outputs"].off("success"));
    assert_eq!(blank["outputs"]["found"], 0);
    let hurt = run(
        &doc,
        "penalty_die",
        json!({}),
        json!({"force": {"tens": [10, 4], "units": [6]}, "actor": "ada"}),
    );
    assert_eq!(hurt["outputs"]["total"], 46);
    assert!(hurt["outputs"].off("success"));
    assert_eq!(hurt["outputs"]["found"], 0);
}

fn skill(engine: &Table, actor: &str) -> Value {
    engine.sheet(actor)["skills"]["Spot Hidden"].clone()
}

fn open(shelf: &Shelf, campaign: &str) -> Table {
    let doc = book("bonus_die", json!({"spot": SPOT}));
    shelf.save(json!({
        "id": "bonus-die",
        "name": "Bonus die",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Cellar",
        "ruleset": "bonus-die",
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
fn a_new_campaign_keeps_the_helpful_tens_digit_and_leaves_the_other_seat() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "bonus-rust");
    let offer = engine.offer("ada", "bonus_die");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "spot"), SPOT);
    assert_eq!(engine.value("bo", "spot"), SPOT);
    assert_eq!(engine.value("ada", "found"), 0);
    assert_eq!(engine.value("bo", "found"), 0);
    assert_eq!(skill(&engine, "ada"), ADA_SHEET);
    assert_eq!(skill(&engine, "bo"), BO_SHEET);

    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "bonus_die",
            json!({"target": "ada", "command_id": "bonus-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));

    // Seed 7: 6, 3, 7 keeps 3. 37 is over 25 and under Bo's sheet of 95.
    let missed = engine.act("ada", "bonus_die", json!({"command_id": "bonus-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(list(engine.thrown().rows().iter()), json!([6, 3, 7]));
    assert_eq!(engine.value("ada", "shown"), 37);
    assert_eq!(engine.value("ada", "found"), 0);
    assert_eq!(engine.value("ada", "spot"), SPOT);
    assert_eq!(engine.value("bo", "shown"), 0);
    assert_eq!(engine.value("bo", "found"), 0);
    assert_eq!(skill(&engine, "ada"), ADA_SHEET);
    assert_eq!(skill(&engine, "bo"), BO_SHEET);

    // 1 and 2, units 9. The higher tens digit is 29, still a miss.
    // The lower digit would have been 19 and would have granted.
    let hurt = engine.act("bo", "penalty_die", json!({"command_id": "penalty-miss"}));
    assert!(hurt.off("hit"));
    assert_eq!(engine.value("bo", "shown"), 29);
    assert_eq!(engine.value("bo", "found"), 0);
    assert_eq!(engine.value("bo", "spot"), SPOT);
    assert_eq!(engine.value("ada", "shown"), 37);
    assert_eq!(engine.value("ada", "found"), 0);
    assert_eq!(skill(&engine, "bo"), BO_SHEET);

    // 2 and 6, units 10. The zero face makes 20, which Ada's sheet of
    // 15 would refuse and this seat's rating of 25 grants.
    let helped = engine.act("ada", "bonus_die", json!({"command_id": "bonus-hit"}));
    assert!(helped.on("hit"));
    assert_eq!(
        list(json!(engine.thrown().rows()[6..]).rows().iter()),
        json!([2, 6, 10])
    );
    assert_eq!(engine.value("ada", "shown"), 20);
    assert_eq!(engine.value("ada", "found"), 1);
    assert_eq!(engine.value("ada", "spot"), SPOT);
    assert_eq!(engine.value("bo", "shown"), 29);
    assert_eq!(engine.value("bo", "found"), 0);
    assert_eq!(engine.value("bo", "spot"), SPOT);
    assert_eq!(skill(&engine, "ada"), ADA_SHEET);
    assert_eq!(skill(&engine, "bo"), BO_SHEET);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "shown"), 20);
    assert_eq!(restored.value("ada", "found"), 1);
    assert_eq!(restored.value("bo", "shown"), 29);
    assert_eq!(restored.value("bo", "found"), 0);
    assert_eq!(skill(&restored, "ada"), ADA_SHEET);
    assert_eq!(skill(&restored, "bo"), BO_SHEET);
}
