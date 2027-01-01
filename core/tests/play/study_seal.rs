//! Spend Vision to study the seal, on the seated route.
//!
//! Wave 1's first two beats are not this decision. Spending a face point rewrites
//! one face of a character die and recomputes proficiency. Opening a round rolls
//! each bound die and sums that face's icons into a fresh pool. The compiler
//! accepts neither: a die face is not a token face, and an icon pool is not a
//! numeric sum. Study the seal is the next player decision, and it is the page-109
//! shape the compiler already runs. Pay one Vision, sum a d20, add proficiency,
//! compare that total with the authored difficulty, and on a tie mark the sigil
//! for the acting seat.
//!
//! The numbers below were recorded from `Engine.study_mark` on the Slipway
//! barrel. A miss and a one-point partial spend Vision and leave the mark unread.
//! A tie (face 10 plus Vision proficiency 2 against difficulty 12) marks it, grants
//! one face point, and leaves the lid sealed. Dicebound itself stays a Python
//! builtin. A played save with no executor stays on the Python runner.

use serde_json::json;

use crate::table::*;
use crate::written::*;

// Engine.study_mark on the dock, with no omen and no fog shift.
const DOCK_PROFICIENCY: i64 = 2;
const DOCK_DC: i64 = 12;

fn open(shelf: &Shelf, vision: i64, campaign: &str, proficiency: i64, target: i64) -> Table {
    let doc = book(
        "study_seal",
        json!({"vision": vision, "proficiency": proficiency, "target": target}),
    );
    shelf.save(json!({
        "id": "seal-study",
        "name": "Study the seal",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Slipway",
        "ruleset": "seal-study",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}],
        "facts": []
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn the_compiler_accepts_the_sum_the_spend_and_the_branch() {
    let doc = book(
        "study_seal",
        json!({"vision": 1, "proficiency": DOCK_PROFICIENCY, "target": DOCK_DC}),
    );
    assert_eq!(diagnose(&doc), json!([]));
    let profile = json!({
        "id": "seal-study",
        "name": "Study the seal",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let imported = call("import_checks", json!([profile]));
    let action = by_id(&imported["draft"]["rules"]["actions"], "study_seal");
    assert_eq!(action["seat"], "actor.seat.player");
    let costs = &imported["draft"]["rules"]["procedures"][0]["costs"];
    assert_eq!(
        *costs,
        json!([{"account": "actor.resource.vision", "amount": {"literal": 1}}])
    );
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = &host["plan"]["document"]["procedures"][0];
    assert_eq!(stored["id"], "study_seal");
    assert_eq!(stored["steps"][0]["mode"], "sum");
    assert_eq!(stored["cost"], json!([{"resource": "vision", "amount": 1}]));
    assert!(!set(stored["steps"].rows().iter().map(|step| &step["op"])).has("move"));
}

#[test]
fn a_new_campaign_pins_rust_and_python_does_not_judge_the_study() {
    let shelf = &Shelf::new();
    let engine = open(shelf, 2, "study-rust", DOCK_PROFICIENCY, DOCK_DC);
    let offer = engine.offer("ada", "study_seal");
    assert_eq!(offer["target"], "self");
    assert_eq!(offer["cost"], json!({"vision": 1}));
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("bo", "vision"), 2);
    assert_eq!(engine.value("bo", "sigil"), 0);

    // Seed 7's first two d20s are 11 then 5. Replay starts that stream
    // over, so the live study has to draw from it too.
    engine.roll_with(Dice::Seed(7));
    let seen = engine.act("ada", "study_seal", json!({"command_id": "study-tie"}));
    assert!(seen.on("hit"));
    assert_eq!(seen["roll"], 11);
    assert_eq!(engine.value("ada", "vision"), 1);
    assert_eq!(engine.value("ada", "sigil"), 1);
    assert_eq!(engine.value("ada", "face_points"), 1);
    assert_eq!(engine.value("ada", "insight"), 1);
    assert_eq!(engine.value("bo", "sigil"), 0);
    assert_eq!(engine.value("bo", "vision"), 2);
    assert_eq!(
        engine.offer("ada", "study_seal")["blocked"],
        "Requirement not met"
    );
    assert!(engine.offer("bo", "study_seal").off("blocked"));

    let refused = denied(|| engine.act("ada", "study_seal", json!({"command_id": "study-again"})));
    assert!(refused.contains("Requirement not met"));
    assert_eq!(engine.value("ada", "vision"), 1);
    assert_eq!(engine.value("ada", "sigil"), 1);
    assert_eq!(engine.value("ada", "face_points"), 1);

    let again = engine.act("ada", "study_seal", json!({"command_id": "study-tie"}));
    assert!(again["duplicate"].truthy());
    assert_eq!(engine.value("ada", "vision"), 1);

    let rolled = engine.thrown();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "study_seal",
            json!({"target": "ada", "command_id": "study-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.value("ada", "vision"), 1);
    assert_eq!(engine.value("ada", "sigil"), 1);
    assert_eq!(engine.value("bo", "vision"), 2);
    assert_eq!(engine.value("bo", "sigil"), 0);
    assert_eq!(engine.thrown(), rolled);

    let missed = engine.act("bo", "study_seal", json!({"command_id": "study-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(missed["roll"], 5);
    assert_eq!(engine.value("bo", "vision"), 1);
    assert_eq!(engine.value("bo", "sigil"), 0);
    assert_eq!(engine.value("bo", "face_points"), 0);
    assert_eq!(engine.value("bo", "insight"), 1);
    assert_eq!(engine.value("ada", "sigil"), 1);
    assert_eq!(engine.value("ada", "vision"), 1);
    assert!(engine.offer("bo", "study_seal").off("blocked"));

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "sigil"), 1);
    assert_eq!(restored.value("ada", "vision"), 1);
    assert_eq!(restored.value("bo", "sigil"), 0);
    assert_eq!(restored.value("bo", "vision"), 1);
    assert_eq!(
        restored.offer("ada", "study_seal")["blocked"],
        "Requirement not met"
    );
}

#[test]
fn no_vision_is_refused_by_rust_and_leaves_the_seat_unchanged() {
    let shelf = &Shelf::new();
    let engine = open(shelf, 0, "study-empty", DOCK_PROFICIENCY, DOCK_DC);
    assert_eq!(
        engine.offer("ada", "study_seal")["blocked"],
        "Insufficient Vision"
    );
    let before = engine.game();
    let refused = denied(|| engine.act("ada", "study_seal", json!({"command_id": "study-empty"})));
    assert!(refused.contains("Insufficient Vision"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "sigil"), 0);
    assert_eq!(engine.value("ada", "face_points"), 0);
    engine.replays();
}
