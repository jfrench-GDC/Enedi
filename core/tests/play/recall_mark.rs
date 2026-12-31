//! Spend Insight to recall a mark that has already been seen.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Glance does not write the memory. Study can mark the sigil and still leave
//! `dock-barrel` out of the journal. Recall spends one Insight, once, and writes
//! that existing passage for the acting character. A second recall does not spend.
//! Opening the barrel is still the pry, and it does not write the clue. Dicebound
//! stays a Python builtin.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

// The Slipway starter's existing passage. The procedure names the fact; it does not write this.
const MARK: &str = "A strange sigil, pressed into the crimson wax sealing the barrel. I have seen that mark before, or dreamed I have. Somewhere in the margins of a case that never made the papers.";

fn knows(engine: &Table, actor: &str) -> bool {
    engine.knows(actor, "dock-barrel")
}

fn pages(engine: &Table, actor: &str) -> Value {
    list(
        engine
            .journal(actor)
            .rows()
            .iter()
            .map(|entry| &entry["id"]),
    )
}

fn open(shelf: &Shelf, insight: i64, campaign: &str, sigil: i64, doc: &Value) -> Table {
    let doc = if doc.is_null() {
        book("recall_mark", json!({"insight": insight, "sigil": sigil}))
    } else {
        doc.clone()
    };
    shelf.save(json!({
        "id": "mark-recall",
        "name": "Recall the mark",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Slipway",
        "ruleset": "mark-recall",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}],
        "facts": [{"id": "dock-barrel", "text": MARK, "known_by": []}],
        "journal": [
            {
                "id": "dock-barrel",
                "title": "The Red-Marked Barrel",
                "text": MARK,
                "unlock": {"on": "learn", "fact": "dock-barrel"}
            }
        ]
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn the_compiler_grants_the_declared_fact_and_the_pin_keeps_a_branch() {
    let shelf = &Shelf::new();
    let doc = book("recall_mark", json!({"insight": 1}));
    assert_eq!(diagnose(&doc), json!([]));
    let mut profile = json!({
        "id": "mark-recall",
        "name": "Recall the mark",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut imported = call("import_checks", json!([profile]));
    let steps = by_id(&imported["draft"]["rules"]["procedures"], "recall_mark")["steps"].clone();
    assert_eq!(
        steps[0]["effect"],
        json!({"op": "grant", "fact": "actor.fact.dock-barrel"})
    );
    assert_eq!(steps[1]["effect"]["account"], "actor.resource.recalled");
    assert_eq!(
        imported["draft"]["rules"]["procedures"][0]["costs"],
        json!([{"account": "actor.resource.insight", "amount": {"literal": 1}}])
    );
    assert_eq!(
        imported["draft"]["rules"]["procedures"][0]["available"],
        json!({
            "kind": "all",
            "of": [
                {
                    "kind": "compare",
                    "op": "eq",
                    "left": {"read": "actor.resource.sigil"},
                    "right": {"literal": 1}
                },
                {
                    "kind": "compare",
                    "op": "eq",
                    "left": {"read": "actor.resource.recalled"},
                    "right": {"literal": 0}
                }
            ]
        })
    );
    let sigil = by_id(&imported["draft"]["rules"]["resources"], "sigil").clone();
    assert_eq!(sigil["initial"], 0);
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = &host["plan"]["document"]["procedures"][0];
    assert_eq!(stored["steps"][0]["op"], "emit");
    assert_eq!(stored["steps"][0]["payload"]["fact"], "dock-barrel");
    assert_eq!(
        stored["cost"],
        json!([{"resource": "insight", "amount": 1}])
    );
    let mut branched = book("recall_mark", json!({"insight": 1}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [
                {
                    "op": "emit",
                    "for": "scenario",
                    "event": "learn",
                    "payload": {"fact": "dock-barrel"}
                }
            ]
        }
    ]);
    profile["procedures"] = branched.clone();
    imported = call("import_checks", json!([profile]));
    assert_eq!(imported["scope"], "procedure_document");
    assert_eq!(diagnose(&branched), json!([]));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"],
        "emit"
    );
    let mut seen = book("recall_mark", json!({"insight": 1, "sigil": 1}));
    seen["procedures"][0]["steps"] = branched["procedures"][0]["steps"].clone();
    let engine = open(shelf, 1, "recall-branched", 1, &seen);
    let granted = engine.act(
        "ada",
        "recall_mark",
        json!({"command_id": "recall-branched"}),
    );
    assert_eq!(granted["outcome"]["id"], "resolved");
    assert!(knows(&engine, "ada"));
    assert!(!knows(&engine, "bo"));
    assert_eq!(pages(&engine, "ada"), json!(["dock-barrel"]));
}

#[test]
fn the_pin_keeps_a_branch_that_takes_its_first_arm() {
    let shelf = &Shelf::new();
    let doc = book("recall_mark", json!({"insight": 1}));
    let mut profile = json!({
        "id": "mark-recall",
        "name": "Recall the mark",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut branched = book("recall_mark", json!({"insight": 1}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"lit": true, "type": "boolean"},
            "then": [
                {
                    "op": "emit",
                    "for": "scenario",
                    "event": "learn",
                    "payload": {"fact": "dock-barrel"}
                }
            ]
        }
    ]);
    profile["procedures"] = branched.clone();
    let imported = call("import_checks", json!([profile]));
    assert_eq!(imported["scope"], "procedure_document");
    assert_eq!(diagnose(&branched), json!([]));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"],
        "emit"
    );
    let mut seen = book("recall_mark", json!({"insight": 1, "sigil": 1}));
    seen["procedures"][0]["steps"] = branched["procedures"][0]["steps"].clone();
    let engine = open(shelf, 1, "recall-branched", 1, &seen);
    let granted = engine.act(
        "ada",
        "recall_mark",
        json!({"command_id": "recall-branched"}),
    );
    assert_eq!(granted["outcome"]["id"], "resolved");
    assert!(knows(&engine, "ada"));
    assert!(!knows(&engine, "bo"));
    assert_eq!(pages(&engine, "ada"), json!(["dock-barrel"]));
}

#[test]
fn an_unseen_mark_is_refused_before_it_spends() {
    let shelf = &Shelf::new();
    let engine = open(shelf, 1, "recall-unseen", 0, &Value::Null);
    assert_eq!(
        engine.offer("ada", "recall_mark")["blocked"],
        "Requirement not met"
    );
    assert_eq!(engine.value("ada", "sigil"), 0);
    let before = engine.game();
    let refused =
        denied(|| engine.act("ada", "recall_mark", json!({"command_id": "recall-unseen"})));
    assert!(refused.contains("Requirement not met"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.value("ada", "insight"), 1);
    assert_eq!(engine.value("ada", "sigil"), 0);
    assert_eq!(engine.value("ada", "recalled"), 0);
    assert_eq!(engine.value("bo", "insight"), 1);
    assert_eq!(engine.value("bo", "sigil"), 0);
    assert!(!knows(&engine, "ada"));
    assert!(!knows(&engine, "bo"));
    assert!(!pages(&engine, "ada").has("dock-barrel"));
    assert!(!pages(&engine, "bo").has("dock-barrel"));
    engine.replays();
}

#[test]
fn cp07_one_grant_survives_reload_without_opening_the_other_journal() {
    let shelf = &Shelf::new();
    let request = json!({
        "type": "kernel_action",
        "actor": "ada",
        "action": "recall_mark",
        "command_id": "private-grant"
    });
    let engine = open(shelf, 1, "private-grant", 1, &Value::Null);
    press(&engine, &request);
    let restored = engine.reopened();
    assert!(press(&restored, &request).on("duplicate"));
    assert!(knows(&restored, "ada"));
    assert!(!knows(&restored, "bo"));
    assert_eq!(pages(&restored, "ada"), json!(["dock-barrel"]));
    assert!(!pages(&restored, "bo").has("dock-barrel"));
    assert!(!text(restored.journal("bo")).contains(MARK));
    assert_eq!(restored.value("ada", "insight"), 0);
    assert_eq!(restored.value("bo", "insight"), 1);
    assert!(restored.offer("ada", "recall_mark").on("blocked"));
    assert!(restored.offer("bo", "recall_mark").off("blocked"));
    engine.replays();
}

#[test]
fn a_new_campaign_grants_the_fact_to_one_seat_and_a_second_recall_spends_nothing() {
    let shelf = &Shelf::new();
    let engine = open(shelf, 1, "recall-rust", 1, &Value::Null);
    let offer = engine.offer("ada", "recall_mark");
    assert_eq!(offer["target"], "self");
    assert_eq!(offer["cost"], json!({"insight": 1}));
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "sigil"), 1);
    assert!(!knows(&engine, "ada"));
    assert!(!knows(&engine, "bo"));
    assert!(!pages(&engine, "ada").has("dock-barrel"));

    let seen = engine.act("ada", "recall_mark", json!({"command_id": "recall-once"}));
    assert_eq!(seen["outcome"]["id"], "resolved");
    assert_eq!(engine.value("ada", "insight"), 0);
    assert_eq!(engine.value("ada", "recalled"), 1);
    assert!(knows(&engine, "ada"));
    assert!(!knows(&engine, "bo"));
    assert_eq!(pages(&engine, "ada"), json!(["dock-barrel"]));
    assert!(!pages(&engine, "bo").has("dock-barrel"));
    let page = by_id(&engine.journal("ada"), "dock-barrel").clone();
    assert!(page["text"]
        .s()
        .to_lowercase()
        .contains("seen that mark before"));
    assert!(page["text"]
        .s()
        .to_lowercase()
        .contains("margins of a case"));
    assert_eq!(engine.value("bo", "insight"), 1);
    assert_eq!(engine.value("bo", "recalled"), 0);
    assert_eq!(
        engine.offer("ada", "recall_mark")["blocked"],
        "Requirement not met"
    );
    assert!(engine.offer("bo", "recall_mark").off("blocked"));

    let refused =
        denied(|| engine.act("ada", "recall_mark", json!({"command_id": "recall-again"})));
    assert!(refused.contains("Requirement not met"));
    assert_eq!(engine.value("ada", "insight"), 0);
    assert_eq!(engine.value("ada", "recalled"), 1);
    assert_eq!(
        pages(&engine, "ada")
            .rows()
            .iter()
            .filter(|row| **row == "dock-barrel")
            .count(),
        1
    );
    assert!(!knows(&engine, "bo"));

    let again = engine.act("ada", "recall_mark", json!({"command_id": "recall-once"}));
    assert!(again["duplicate"].truthy());
    assert_eq!(engine.value("ada", "insight"), 0);

    let aimed = denied(|| {
        engine.act(
            "bo",
            "recall_mark",
            json!({"target": "ada", "command_id": "recall-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.value("bo", "insight"), 1);
    assert_eq!(engine.value("bo", "recalled"), 0);
    assert!(!knows(&engine, "bo"));
    assert!(knows(&engine, "ada"));

    let other = engine.act("bo", "recall_mark", json!({"command_id": "recall-bo"}));
    assert_eq!(other["outcome"]["id"], "resolved");
    assert_eq!(engine.value("bo", "insight"), 0);
    assert_eq!(engine.value("bo", "recalled"), 1);
    assert!(knows(&engine, "bo"));
    assert_eq!(pages(&engine, "bo"), json!(["dock-barrel"]));
    assert_eq!(engine.value("ada", "insight"), 0);
    assert_eq!(
        pages(&engine, "ada")
            .rows()
            .iter()
            .filter(|row| **row == "dock-barrel")
            .count(),
        1
    );

    engine.replays();

    let restored = engine.reopened_with(Dice::Faces(vec![]));
    assert!(knows(&restored, "ada"));
    assert!(knows(&restored, "bo"));
    assert_eq!(restored.value("ada", "insight"), 0);
    assert_eq!(restored.value("bo", "insight"), 0);
    assert_eq!(pages(&restored, "ada"), json!(["dock-barrel"]));
    assert_eq!(pages(&restored, "bo"), json!(["dock-barrel"]));
    assert_eq!(
        restored.offer("ada", "recall_mark")["blocked"],
        "Requirement not met"
    );
}

#[test]
fn no_insight_is_refused_by_rust_and_leaves_the_seat_unchanged() {
    let shelf = &Shelf::new();
    let engine = open(shelf, 0, "recall-empty", 1, &Value::Null);
    assert_eq!(
        engine.offer("ada", "recall_mark")["blocked"],
        "Insufficient Insight"
    );
    let before = engine.game();
    let refused =
        denied(|| engine.act("ada", "recall_mark", json!({"command_id": "recall-empty"})));
    assert!(refused.contains("Insufficient Insight"));
    assert_eq!(engine.game(), before);
    assert!(!knows(&engine, "ada"));
    assert_eq!(engine.value("ada", "recalled"), 0);
    assert!(!pages(&engine, "ada").has("dock-barrel"));
    engine.replays();
}
