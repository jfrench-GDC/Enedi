//! Seal this seat to the live Frame digest. No die.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Engine.quorum_move seal writes this seat's seal to frame_digest(frame).
//! consensus_sealed is true only when every party seat sealed the same digest. A
//! seated empty Frame is refused. Each seal writes the live digest. Drift,
//! win_predicate, propose, and retrieve stay on their own seated or catalog
//! paths. Quorum stays a Python builtin.

use serde_json::{json, Value};

use crate::books::*;
use crate::table::*;
use crate::written::*;

const ADA_ROLE: &str = "composer";
const BO_ROLE: &str = "scout";

fn digest() -> Value {
    json!(digest_of(&quorum_seal_document(false), &json!(["carrier"])))
}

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

// The book itself, before a table plays it.

#[test]
fn the_procedure_sets_sealed_from_the_digest_and_uses_no_die() {
    let doc = quorum_seal_document(false);
    assert_eq!(diagnose(&doc), json!([]));
    let seal = by_id(&doc["procedures"], "seal");
    assert!(!list(seal["steps"].rows().iter().map(|step| &step["op"])).has("roll"));
    assert_eq!(
        seal["steps"][0],
        json!({
            "op": "adjust",
            "resource": "sealed",
            "set": {"ref": "zone.frame", "reading": "digest"}
        })
    );
    assert_eq!(
        seal["steps"][1],
        json!({"op": "adjust", "resource": "sealed_mark", "amount": {"lit": 1}})
    );
    assert_eq!(
        seal["available"],
        json!({
            "all": [
                {"calc": "gte", "of": [{"ref": "zone.frame", "reading": "digest"}, {"lit": 1}]},
                {"calc": "eq", "of": [{"ref": "resource.sealed"}, {"lit": 0}]}
            ]
        })
    );
    let mut profile = json!({
        "id": "quorum-seal",
        "name": "Seal",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let mut stored = by_id(&host["plan"]["document"]["procedures"], "seal").clone();
    assert_eq!(
        stored["steps"][0]["set"],
        json!({"ref": "zone.frame", "reading": "digest"})
    );
    assert_eq!(stored["steps"][1]["amount"], json!({"lit": 1}));
    let mut standin = quorum_seal_document(false);
    standin["values"] =
        json!([{"id": "digest", "label": "Digest", "type": "number", "initial": digest()}]);
    standin["procedures"][0]["steps"][0]["set"] = json!({"ref": "value.digest"});
    profile["procedures"] = standin.clone();
    host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    stored = by_id(&host["plan"]["document"]["procedures"], "seal").clone();
    assert_eq!(stored["steps"][0]["set"], json!({"ref": "value.digest"}));
}

#[test]
fn an_empty_digest_is_refused_and_a_digest_seals() {
    let refused = run(
        &quorum_seal_document(true),
        "seal",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(refused["status"], "refused");
    assert_eq!(refused["reason"], "unavailable");

    let mut runner = Runner::new(&quorum_seal_document(false), json!({}));
    let mut sealed = runner.start("seal", json!({}), "ada");
    assert_eq!(sealed["status"], "completed");
    assert_eq!(*kept_by(&sealed, "ada", "sealed"), digest());
    assert_eq!(*kept_by(&sealed, "ada", "sealed_mark"), 1);
    assert_eq!(*kept_by(&sealed, "ada", "hp"), 10);

    let again = runner.start("seal", json!({}), "ada");
    assert_eq!(again["status"], "refused");
    assert_eq!(again["reason"], "unavailable");
    assert_eq!(*runner.held("ada", "sealed"), digest());
    assert_eq!(*runner.held("ada", "sealed_mark"), 1);

    let mut renamed = quorum_seal_document(false);
    renamed["zones"][0]["id"] = json!("ledger");
    let seal = &mut renamed["procedures"][0];
    seal["steps"][0]["set"]["ref"] = json!("zone.ledger");
    seal["available"]["all"][0]["of"][0]["ref"] = json!("zone.ledger");
    sealed = run(&renamed, "seal", json!({}), json!({"actor": "ada"}));
    assert_eq!(sealed["status"], "completed");
    assert_eq!(
        *kept_by(&sealed, "ada", "sealed"),
        digest_of(&renamed, &json!(["carrier"]))
    );
}

fn open(shelf: &Shelf, campaign: &str, empty: bool) -> Table {
    let doc = quorum_seal_document(empty);
    shelf.save(json!({
        "id": "quorum-seal",
        "name": "Seal",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Beacon",
        "ruleset": "quorum-seal",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party(ADA_ROLE, BO_ROLE)
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn the_compiler_sets_sealed_from_the_digest() {
    let doc = quorum_seal_document(false);
    assert_eq!(diagnose(&doc), json!([]));
    let mut profile = json!({
        "id": "quorum-seal",
        "name": "Seal",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let imported = call("import_checks", json!([profile]));
    let steps = &by_id(&imported["draft"]["rules"]["procedures"], "seal")["steps"];
    assert_eq!(
        steps[0],
        json!({
            "op": "effect",
            "effect": {
                "op": "assign",
                "account": "actor.resource.sealed",
                "value": {"read": "actor.zone.frame", "reading": "digest"}
            }
        })
    );
    assert_eq!(
        steps[1],
        json!({
            "op": "effect",
            "effect": {
                "op": "adjust",
                "account": "actor.resource.sealed_mark",
                "delta": {"literal": 1}
            }
        })
    );
    assert_eq!(
        steps[2]["effect"]["value"],
        json!({
            "read": "actor.resource.sealed",
            "reading": "matching",
            "at": {"ref": "zone.frame", "reading": "digest"}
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
                    "left": {"read": "actor.zone.frame", "reading": "digest"},
                    "right": {"literal": 1}
                },
                {
                    "kind": "compare",
                    "op": "eq",
                    "left": {"read": "actor.resource.sealed"},
                    "right": {"literal": 0}
                }
            ]
        })
    );
    let mut host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let mut stored = host["plan"]["document"]["procedures"][0].clone();
    assert_eq!(
        stored["steps"][0]["set"],
        json!({"ref": "zone.frame", "reading": "digest"})
    );
    let mut standin = quorum_seal_document(false);
    standin["values"] =
        json!([{"id": "digest", "label": "Digest", "type": "number", "initial": digest()}]);
    standin["procedures"][0]["steps"][0]["set"] = json!({"ref": "value.digest"});
    profile["procedures"] = standin.clone();
    host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    stored = host["plan"]["document"]["procedures"][0].clone();
    assert_eq!(stored["steps"][0]["set"], json!({"ref": "value.digest"}));
    let mut both = quorum_seal_document(false);
    both["procedures"][0]["steps"] = json!([
        {
            "op": "adjust",
            "resource": "sealed",
            "set": {"ref": "zone.frame", "reading": "digest"},
            "amount": {"lit": 1}
        }
    ]);
    profile["procedures"] = both.clone();
    let refused = denied(|| call("import_checks", json!([profile])));
    assert!(refused.to_lowercase().contains("set or amount"));
}

#[test]
fn a_new_campaign_seals_one_seat_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "quorum-seal-rust", false);
    let offer = engine.offer("ada", "seal");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "sealed"), 0);
    assert_eq!(engine.value("bo", "sealed"), 0);
    assert_eq!(engine.value("ada", "sealed_mark"), 0);
    assert_eq!(engine.value("bo", "sealed_mark"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "hp"), 10);

    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "seal",
            json!({"target": "ada", "command_id": "seal-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "sealed"), 0);
    assert_eq!(engine.value("bo", "sealed"), 0);

    let sealed = engine.act("ada", "seal", json!({"command_id": "seal-ada-ok"}));
    assert_eq!(sealed["outcome"]["id"], "resolved");
    assert!(sealed["roll"].is_null());
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "sealed"), digest());
    assert_eq!(engine.value("ada", "sealed_mark"), 1);
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "sealed"), 0);
    assert_eq!(engine.value("bo", "sealed_mark"), 0);
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(
        engine.offer("ada", "seal")["blocked"],
        "Requirement not met"
    );
    assert!(engine.offer("bo", "seal").off("blocked"));

    let other = engine.act("bo", "seal", json!({"command_id": "seal-bo"}));
    assert_eq!(other["outcome"]["id"], "resolved");
    assert_eq!(engine.value("bo", "sealed"), digest());
    assert_eq!(engine.value("bo", "sealed_mark"), 1);
    assert_eq!(engine.value("ada", "sealed"), digest());
    assert_eq!(engine.value("ada", "sealed_mark"), 1);
    assert_eq!(engine.sheet("ada")["role"], ADA_ROLE);
    assert_eq!(engine.sheet("bo")["role"], BO_ROLE);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "sealed"), digest());
    assert_eq!(restored.value("bo", "sealed"), digest());
    assert_eq!(restored.value("ada", "sealed_mark"), 1);
    assert_eq!(restored.value("bo", "sealed_mark"), 1);
}

#[test]
fn an_empty_digest_campaign_refuses_before_the_write() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "quorum-seal-empty", true);
    assert_eq!(
        engine.offer("ada", "seal")["blocked"],
        "Requirement not met"
    );
    let before = engine.game();
    let empty = denied(|| engine.act("ada", "seal", json!({"command_id": "seal-empty"})));
    assert!(empty.contains("Requirement not met"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.value("ada", "sealed"), 0);
    assert_eq!(engine.value("ada", "sealed_mark"), 0);
    assert_eq!(engine.value("bo", "sealed"), 0);
}
