//! Recount shared drift from the live Frame and peek. No die.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! engines.quorum.recount_drift counts warrants with no cites and not gap, then
//! adds 2 when peeked. The seated route writes that live total onto shared drift,
//! marks failed at or over max_drift, and raises drift_mark when under. A
//! max_drift of zero or an already failed seat is refused. Win, seal, and
//! retrieve stay on their own seated or catalog paths. Quorum stays a Python
//! builtin.

use serde_json::{json, Value};

use crate::books::*;
use crate::table::*;
use crate::written::*;

const UNGROUNDED: i64 = 1;
const PEEKED: i64 = 0;
const PEEKED_ON: i64 = 1;
const MAX_DRIFT: i64 = 3;
const ZERO_MAX: i64 = 0;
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
            "attention": 5,
            "abilities": {"STR": 1}
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 11,
            "max_hp": 11,
            "role": bo_role,
            "attention": 5,
            "abilities": {"STR": 2}
        }
    ])
}

fn kept_in(result: &Value, resource: &str, actor: &str) -> Value {
    let values = &result["values"];
    let personal = cell(actor, resource);
    if values.has(&personal) {
        return values[&personal].clone();
    }
    values[&cell("shared", resource)].clone()
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_sets_drift_from_the_authored_total_and_uses_no_die() {
    let doc = quorum_drift_document(UNGROUNDED, PEEKED, MAX_DRIFT);
    assert_eq!(diagnose(&doc), json!([]));
    let drift = by_id(&doc["procedures"], "drift");
    assert!(!list(drift["steps"].rows().iter().map(|step| &step["op"])).has("roll"));
    assert_eq!(
        drift["steps"][0],
        json!({
            "op": "adjust",
            "resource": "drift",
            "set": {"ref": "zone.frame", "reading": "ungrounded"}
        })
    );
    assert_eq!(drift["steps"][1]["op"], "compare");
    assert_eq!(
        drift["steps"][1],
        json!({
            "op": "compare",
            "as": "margin",
            "left": {"ref": "resource.drift"},
            "right": {"ref": "value.max_drift"}
        })
    );
    assert_eq!(
        drift["available"],
        json!({
            "all": [
                {"calc": "gte", "of": [{"ref": "value.max_drift"}, {"lit": 1}]},
                {"calc": "eq", "of": [{"ref": "resource.failed"}, {"lit": 0}]},
                {"calc": "eq", "of": [{"ref": "resource.drift_mark"}, {"lit": 0}]}
            ]
        })
    );
    let values = object(
        doc["values"]
            .rows()
            .iter()
            .map(|row| (text(&row["id"]), row["initial"].clone())),
    );
    assert_eq!(values["ungrounded"], UNGROUNDED);
    assert_eq!(values["peeked"], PEEKED);
    assert_eq!(values["max_drift"], MAX_DRIFT);
    assert_eq!(values["total"], UNGROUNDED + (PEEKED * 2));
    assert_eq!(doc["zones"][0]["initial"], json!(["rumour"]));
    let mut profile = json!({
        "id": "quorum-drift",
        "name": "Drift",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let mut stored = by_id(&host["plan"]["document"]["procedures"], "drift").clone();
    assert_eq!(
        stored["steps"][0]["set"],
        json!({"ref": "zone.frame", "reading": "ungrounded"})
    );
    assert_eq!(stored["steps"][1]["op"], "compare");
    assert_eq!(stored["steps"][1]["left"], json!({"ref": "resource.drift"}));
    let mut standin = quorum_drift_document(UNGROUNDED, PEEKED, MAX_DRIFT);
    standin["procedures"][0]["steps"] = json!([
        {"op": "adjust", "resource": "drift", "set": {"ref": "value.total"}},
        {"op": "adjust", "resource": "drift_mark", "amount": {"lit": 1}}
    ]);
    profile["procedures"] = standin.clone();
    host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    stored = by_id(&host["plan"]["document"]["procedures"], "drift").clone();
    assert_eq!(stored["steps"][0]["set"], json!({"ref": "value.total"}));
    assert_eq!(stored["steps"][1]["amount"], json!({"lit": 1}));

    let lost = quorum_drift_document(UNGROUNDED, PEEKED_ON, MAX_DRIFT);
    let lost_proc = by_id(&lost["procedures"], "drift");
    assert_eq!(
        lost_proc["steps"][1],
        json!({"op": "adjust", "resource": "drift", "amount": {"lit": 2}})
    );
    let lost_values = object(
        lost["values"]
            .rows()
            .iter()
            .map(|row| (text(&row["id"]), row["initial"].clone())),
    );
    assert_eq!(lost_values["peeked"], PEEKED_ON);
    assert_eq!(lost_values["total"], UNGROUNDED + (PEEKED_ON * 2));
}

#[test]
fn zero_max_is_refused_and_under_max_marks_drift() {
    let refused = run(
        &quorum_drift_document(UNGROUNDED, PEEKED, ZERO_MAX),
        "drift",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(refused["status"], "refused");
    assert_eq!(refused["reason"], "unavailable");

    let mut runner = Runner::new(
        &quorum_drift_document(UNGROUNDED, PEEKED, MAX_DRIFT),
        json!({}),
    );
    let mut marked = runner.start("drift", json!({}), "ada");
    assert_eq!(marked["status"], "completed");
    assert_eq!(
        marked["values"]["[\"shared\", \"drift\"]"],
        UNGROUNDED + (PEEKED * 2)
    );
    assert_eq!(kept_in(&marked, "drift", "ada"), UNGROUNDED + (PEEKED * 2));
    assert_eq!(kept_in(&marked, "drift_mark", "ada"), 1);
    assert_eq!(kept_in(&marked, "failed", "ada"), 0);
    assert_eq!(kept_in(&marked, "hp", "ada"), 10);

    let again = runner.start("drift", json!({}), "ada");
    assert_eq!(again["status"], "refused");
    assert_eq!(again["reason"], "unavailable");
    assert_eq!(*runner.held("shared", "drift"), UNGROUNDED + (PEEKED * 2));
    assert_eq!(*runner.held("ada", "drift_mark"), 1);
    assert_eq!(*runner.held("ada", "failed"), 0);
    let mut personal = quorum_drift_document(UNGROUNDED, PEEKED, MAX_DRIFT);
    for resource in personal["resources"].rows_mut() {
        if resource["id"] == "drift" {
            resource["owner"] = json!("personal");
        }
    }
    personal["procedures"][0]["steps"][0]["set"] = json!({"ref": "value.total"});
    runner = Runner::new(&personal, json!({}));
    marked = runner.start("drift", json!({}), "ada");
    assert_eq!(marked["status"], "completed");
    assert_eq!(*runner.held("ada", "drift"), UNGROUNDED + (PEEKED * 2));

    let lost = run(
        &quorum_drift_document(UNGROUNDED, PEEKED_ON, MAX_DRIFT),
        "drift",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(lost["status"], "completed");
    assert_eq!(
        lost["values"]["[\"shared\", \"drift\"]"],
        UNGROUNDED + (PEEKED_ON * 2)
    );
    assert_eq!(kept_in(&lost, "drift", "ada"), UNGROUNDED + (PEEKED_ON * 2));
    assert_eq!(kept_in(&lost, "failed", "ada"), 1);
    assert_eq!(kept_in(&lost, "drift_mark", "ada"), 0);
    assert_eq!(kept_in(&lost, "hp", "ada"), 10);
}

fn open(shelf: &Shelf, campaign: &str, ungrounded: i64, peeked: i64, max_drift: i64) -> Table {
    let doc = quorum_drift_document(ungrounded, peeked, max_drift);
    shelf.save(json!({
        "id": "quorum-drift",
        "name": "Drift",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Beacon",
        "ruleset": "quorum-drift",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party(ADA_ROLE, BO_ROLE)
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn the_compiler_sets_drift_from_the_total() {
    let doc = quorum_drift_document(UNGROUNDED, PEEKED, MAX_DRIFT);
    assert_eq!(diagnose(&doc), json!([]));
    let mut profile = json!({
        "id": "quorum-drift",
        "name": "Drift",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let mut stored = host["plan"]["document"]["procedures"][0].clone();
    assert_eq!(
        stored["steps"][0]["set"],
        json!({"ref": "zone.frame", "reading": "ungrounded"})
    );
    let mut standin = quorum_drift_document(UNGROUNDED, PEEKED, MAX_DRIFT);
    standin["procedures"][0]["steps"] = json!([
        {"op": "adjust", "resource": "drift", "set": {"ref": "value.total"}},
        {"op": "adjust", "resource": "drift_mark", "amount": {"lit": 1}}
    ]);
    profile["procedures"] = standin.clone();
    let imported = call("import_checks", json!([profile]));
    let steps = &by_id(&imported["draft"]["rules"]["procedures"], "drift")["steps"];
    assert_eq!(
        steps[0],
        json!({
            "op": "effect",
            "effect": {
                "op": "assign",
                "account": "table.resource.drift",
                "value": {"read": "settings.value.total"}
            }
        })
    );
    assert_eq!(
        steps[1],
        json!({
            "op": "effect",
            "effect": {
                "op": "adjust",
                "account": "actor.resource.drift_mark",
                "delta": {"literal": 1}
            }
        })
    );
    assert_eq!(
        imported["draft"]["rules"]["procedures"][0]["available"],
        json!({
            "kind": "all",
            "of": [
                {
                    "kind": "compare",
                    "op": "gte",
                    "left": {"read": "settings.value.max_drift"},
                    "right": {"literal": 1}
                },
                {
                    "kind": "compare",
                    "op": "eq",
                    "left": {"read": "actor.resource.failed"},
                    "right": {"literal": 0}
                },
                {
                    "kind": "compare",
                    "op": "eq",
                    "left": {"read": "actor.resource.drift_mark"},
                    "right": {"literal": 0}
                }
            ]
        })
    );
    host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    stored = host["plan"]["document"]["procedures"][0].clone();
    assert_eq!(stored["steps"][0]["set"], json!({"ref": "value.total"}));
    let mut both = quorum_drift_document(UNGROUNDED, PEEKED, MAX_DRIFT);
    both["procedures"][0]["steps"] = json!([
        {
            "op": "adjust",
            "resource": "drift",
            "set": {"ref": "zone.frame", "reading": "ungrounded"},
            "amount": {"lit": 1}
        }
    ]);
    profile["procedures"] = both.clone();
    let refused = denied(|| call("import_checks", json!([profile])));
    assert!(refused.to_lowercase().contains("set or amount"));
}

#[test]
fn a_new_campaign_marks_one_seat_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "quorum-drift-rust", UNGROUNDED, PEEKED, MAX_DRIFT);
    let offer = engine.offer("ada", "drift");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "drift"), 0);
    assert_eq!(engine.value("bo", "drift"), 0);
    assert_eq!(engine.value("ada", "drift_mark"), 0);
    assert_eq!(engine.value("bo", "drift_mark"), 0);
    assert_eq!(engine.value("ada", "failed"), 0);
    assert_eq!(engine.value("bo", "failed"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "hp"), 10);

    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "drift",
            json!({"target": "ada", "command_id": "drift-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "drift"), 0);
    assert_eq!(engine.value("bo", "drift"), 0);

    let marked = engine.act("ada", "drift", json!({"command_id": "drift-ada-ok"}));
    assert_eq!(marked["outcome"]["id"], "resolved");
    assert!(marked["roll"].is_null());
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "drift"), UNGROUNDED + (PEEKED * 2));
    assert_eq!(engine.value("ada", "drift_mark"), 1);
    assert_eq!(engine.value("ada", "failed"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "drift"), UNGROUNDED + (PEEKED * 2));
    assert_eq!(engine.value("bo", "drift_mark"), 0);
    assert_eq!(engine.value("bo", "failed"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(
        engine.offer("ada", "drift")["blocked"],
        "Requirement not met"
    );
    assert!(engine.offer("bo", "drift").off("blocked"));

    let other = engine.act("bo", "drift", json!({"command_id": "drift-bo"}));
    assert_eq!(other["outcome"]["id"], "resolved");
    assert_eq!(engine.value("bo", "drift"), UNGROUNDED + (PEEKED * 2));
    assert_eq!(engine.value("bo", "drift_mark"), 1);
    assert_eq!(engine.value("ada", "drift"), UNGROUNDED + (PEEKED * 2));
    assert_eq!(engine.value("ada", "drift_mark"), 1);
    assert_eq!(engine.sheet("ada")["role"], ADA_ROLE);
    assert_eq!(engine.sheet("bo")["role"], BO_ROLE);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "drift"), UNGROUNDED + (PEEKED * 2));
    assert_eq!(restored.value("bo", "drift"), UNGROUNDED + (PEEKED * 2));
    assert_eq!(restored.value("ada", "drift_mark"), 1);
    assert_eq!(restored.value("bo", "drift_mark"), 1);
}

#[test]
fn a_peeked_campaign_marks_failed_at_max_drift() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "quorum-drift-peek", UNGROUNDED, PEEKED_ON, MAX_DRIFT);
    assert!(engine.offer("ada", "drift").off("blocked"));
    let lost = engine.act("ada", "drift", json!({"command_id": "drift-peek"}));
    assert_eq!(lost["outcome"]["id"], "resolved");
    assert_eq!(engine.value("ada", "drift"), UNGROUNDED + (PEEKED_ON * 2));
    assert_eq!(engine.value("ada", "failed"), 1);
    assert_eq!(engine.value("ada", "drift_mark"), 0);
    assert_eq!(engine.value("bo", "drift"), UNGROUNDED + (PEEKED_ON * 2));
    assert_eq!(engine.value("bo", "failed"), 0);
    assert_eq!(
        engine.offer("ada", "drift")["blocked"],
        "Requirement not met"
    );

    let before = engine.game();
    let again = denied(|| engine.act("ada", "drift", json!({"command_id": "drift-peek-again"})));
    assert!(again.contains("Requirement not met"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.value("ada", "failed"), 1);
}

#[test]
fn a_zero_max_campaign_refuses_before_the_write() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "quorum-drift-empty", UNGROUNDED, PEEKED, ZERO_MAX);
    assert_eq!(
        engine.offer("ada", "drift")["blocked"],
        "Requirement not met"
    );
    let before = engine.game();
    let empty = denied(|| engine.act("ada", "drift", json!({"command_id": "drift-empty"})));
    assert!(empty.contains("Requirement not met"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.value("ada", "drift"), 0);
    assert_eq!(engine.value("ada", "drift_mark"), 0);
    assert_eq!(engine.value("ada", "failed"), 0);
    assert_eq!(engine.value("bo", "drift"), 0);
}
