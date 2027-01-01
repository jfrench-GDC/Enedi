//! Lock the Frame when live seals and drift clear the authored win. No die.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! engines.quorum.win_predicate is true when seals meet the protocol for the
//! current frame_digest and false when drift is at or over max. A seated lock
//! requires this seat's seal to match the live digest, shared matching seals to
//! meet the authored party size, shared drift under max_drift, and a grounded
//! Frame. Catalog pulse close still decides a builtin campaign. Retrieve, seal,
//! and drift stay on their own ownership rows.

use serde_json::{json, Value};

use crate::books::*;
use crate::table::*;
use crate::written::*;

const MAX_DRIFT: i64 = 3;

fn digest() -> Value {
    json!(digest_of(
        &quorum_win_document(json!({})),
        &json!(["carrier"])
    ))
}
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
fn the_procedure_locks_without_a_die() {
    let doc = quorum_win_document(json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let lock = by_id(&doc["procedures"], "lock");
    assert!(!list(lock["steps"].rows().iter().map(|step| &step["op"])).has("roll"));
    assert_eq!(
        lock["steps"][0],
        json!({"op": "adjust", "resource": "locked", "amount": {"lit": 1}})
    );
    assert_eq!(
        lock["steps"][1],
        json!({"op": "adjust", "resource": "won", "amount": {"lit": 1}})
    );
    assert_eq!(
        lock["steps"][2],
        json!({
            "op": "adjust",
            "resource": "drift",
            "set": {"ref": "zone.frame", "reading": "ungrounded"}
        })
    );
    assert_eq!(
        lock["available"]["all"][1],
        json!({
            "calc": "eq",
            "of": [{"ref": "resource.sealed"}, {"ref": "zone.frame", "reading": "digest"}]
        })
    );
    assert_eq!(
        lock["available"]["all"][2],
        json!({
            "calc": "gte",
            "of": [{"ref": "resource.matching_seals"}, {"ref": "value.min_seals"}]
        })
    );
    assert_eq!(
        lock["available"],
        json!({
            "all": [
                {"calc": "gte", "of": [{"ref": "resource.sealed"}, {"lit": 1}]},
                {
                    "calc": "eq",
                    "of": [
                        {"ref": "resource.sealed"},
                        {"ref": "zone.frame", "reading": "digest"}
                    ]
                },
                {
                    "calc": "gte",
                    "of": [{"ref": "resource.matching_seals"}, {"ref": "value.min_seals"}]
                },
                {
                    "calc": "gte",
                    "of": [
                        {
                            "ref": "resource.sealed",
                            "reading": "matching",
                            "at": {"ref": "zone.frame", "reading": "digest"}
                        },
                        {"ref": "value.min_seals"}
                    ]
                },
                {"calc": "lt", "of": [{"ref": "value.peek_drift"}, {"ref": "value.max_drift"}]},
                {
                    "calc": "eq",
                    "of": [{"ref": "zone.frame", "reading": "ungrounded"}, {"lit": 0}]
                },
                {"calc": "eq", "of": [{"ref": "resource.locked"}, {"lit": 0}]}
            ]
        })
    );
    let profile = json!({
        "id": "quorum-win",
        "name": "Lock",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "lock");
    assert_eq!(stored["steps"][0]["amount"], json!({"lit": 1}));
    assert_eq!(stored["steps"][1]["amount"], json!({"lit": 1}));
    assert_eq!(
        stored["steps"][2]["set"],
        json!({"ref": "zone.frame", "reading": "ungrounded"})
    );
}

#[test]
fn empty_seal_high_drift_and_already_locked_are_refused() {
    let empty = run(
        &quorum_win_document(json!({})),
        "lock",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(empty["status"], "refused");
    assert_eq!(empty["reason"], "unavailable");

    let high = run(
        &quorum_win_document(
            json!({"sealed": digest(), "matching_seals": 2, "peeked": 1, "max_drift": 2}),
        ),
        "lock",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(high["status"], "refused");
    assert_eq!(high["reason"], "unavailable");

    let mut peer_runner = Runner::new(&quorum_win_document(json!({})), json!({}));
    assert_eq!(
        peer_runner.start("seal", json!({}), "ada")["status"],
        "completed"
    );
    let peer = peer_runner.start("lock", json!({}), "ada");
    assert_eq!(peer["status"], "refused");
    assert_eq!(peer["reason"], "unavailable");

    let mut runner = Runner::new(&quorum_win_document(json!({})), json!({}));
    assert_eq!(
        runner.start("seal", json!({}), "ada")["status"],
        "completed"
    );
    assert_eq!(runner.start("lock", json!({}), "ada")["status"], "refused");
    assert_eq!(runner.start("seal", json!({}), "bo")["status"], "completed");
    let locked = runner.start("lock", json!({}), "ada");
    assert_eq!(locked["status"], "completed");
    assert_eq!(kept_in(&locked, "locked", "ada"), 1);
    assert_eq!(kept_in(&locked, "won", "ada"), 1);
    assert_eq!(kept_in(&locked, "sealed", "ada"), digest());
    assert_eq!(locked["values"]["[\"shared\", \"drift\"]"], 0);
    assert_eq!(kept_in(&locked, "drift", "ada"), 0);
    assert_eq!(kept_in(&locked, "hp", "ada"), 10);

    let again = runner.start("lock", json!({}), "ada");
    assert_eq!(again["status"], "refused");
    assert_eq!(again["reason"], "unavailable");
    assert_eq!(*runner.held("ada", "locked"), 1);
    assert_eq!(*runner.held("ada", "won"), 1);
}

fn open(shelf: &Shelf, campaign: &str, doc_kwargs: Value) -> Table {
    let doc = quorum_win_document(doc_kwargs.clone());
    shelf.save(json!({
        "id": "quorum-win",
        "name": "Lock",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Beacon",
        "ruleset": "quorum-win",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party(ADA_ROLE, BO_ROLE)
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn the_compiler_locks_from_sealed_and_drift_guards() {
    let doc = quorum_win_document(json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let mut profile = json!({
        "id": "quorum-win",
        "name": "Lock",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let imported = call("import_checks", json!([profile]));
    let lock = by_id(&imported["draft"]["rules"]["procedures"], "lock");
    let steps = &lock["steps"];
    assert_eq!(
        steps[0],
        json!({
            "op": "effect",
            "effect": {
                "op": "adjust",
                "account": "actor.resource.locked",
                "delta": {"literal": 1}
            }
        })
    );
    assert_eq!(
        steps[1],
        json!({
            "op": "effect",
            "effect": {"op": "adjust", "account": "actor.resource.won", "delta": {"literal": 1}}
        })
    );
    assert_eq!(
        steps[2],
        json!({
            "op": "effect",
            "effect": {
                "op": "assign",
                "account": "table.resource.drift",
                "value": {"read": "actor.zone.frame", "reading": "ungrounded"}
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
    assert_eq!(
        lock["available"]["of"][1],
        json!({
            "kind": "compare",
            "op": "eq",
            "left": {"read": "actor.resource.sealed"},
            "right": {"read": "actor.zone.frame", "reading": "digest"}
        })
    );
    assert_eq!(
        lock["available"]["of"][2],
        json!({
            "kind": "compare",
            "op": "gte",
            "left": {"read": "table.resource.matching_seals"},
            "right": {"read": "settings.value.min_seals"}
        })
    );
    assert_eq!(
        lock["available"]["of"][3]["left"],
        json!({
            "read": "actor.resource.sealed",
            "reading": "matching",
            "at": {"ref": "zone.frame", "reading": "digest"}
        })
    );
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "lock");
    assert_eq!(stored["steps"][0]["amount"], json!({"lit": 1}));
    assert_eq!(
        stored["steps"][2]["set"],
        json!({"ref": "zone.frame", "reading": "ungrounded"})
    );
    let mut both = quorum_win_document(json!({}));
    by_id_mut(&mut both["procedures"], "lock")["steps"] =
        json!([{"op": "adjust", "resource": "locked", "set": {"lit": 1}, "amount": {"lit": 1}}]);
    profile["procedures"] = both.clone();
    let refused = denied(|| call("import_checks", json!([profile])));
    assert!(refused.to_lowercase().contains("set or amount"));
}

#[test]
fn a_new_campaign_locks_one_seat_and_leaves_the_other() {
    let shelf = &Shelf::new();
    let mut engine = open(
        shelf,
        "quorum-win-rust-sealed",
        json!({"sealed": digest(), "matching_seals": 2}),
    );
    let mut offer = engine.offer("ada", "lock");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "sealed"), digest());
    assert_eq!(engine.value("bo", "sealed"), digest());
    engine = open(shelf, "quorum-win-rust", json!({}));
    offer = engine.offer("ada", "lock");
    assert_eq!(offer["target"], "self");
    assert_eq!(offer["blocked"], "Requirement not met");
    assert_eq!(engine.value("ada", "sealed"), 0);
    assert_eq!(engine.value("bo", "sealed"), 0);
    assert_eq!(engine.value("ada", "locked"), 0);
    assert_eq!(engine.value("bo", "locked"), 0);
    assert_eq!(engine.value("ada", "won"), 0);
    assert_eq!(engine.value("bo", "won"), 0);
    assert_eq!(engine.value("ada", "drift"), 0);
    assert_eq!(engine.value("ada", "hp"), 10);

    let mut before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "seal",
            json!({"target": "ada", "command_id": "seal-ada-aimed"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "locked"), 0);
    assert_eq!(engine.value("bo", "locked"), 0);

    assert_eq!(
        engine.act("ada", "seal", json!({"command_id": "seal-ada"}))["outcome"]["id"],
        "resolved"
    );
    assert_eq!(
        engine.offer("ada", "lock")["blocked"],
        "Requirement not met"
    );
    assert_eq!(
        engine.act("bo", "seal", json!({"command_id": "seal-bo"}))["outcome"]["id"],
        "resolved"
    );
    assert!(engine.offer("ada", "lock").off("blocked"));

    before = engine.game();
    let aimed_lock = denied(|| {
        engine.act(
            "bo",
            "lock",
            json!({"target": "ada", "command_id": "lock-ada"}),
        )
    });
    assert!(aimed_lock.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);

    let locked = engine.act("ada", "lock", json!({"command_id": "lock-ada-ok"}));
    assert_eq!(locked["outcome"]["id"], "resolved");
    assert!(locked["roll"].is_null());
    assert_eq!(engine.thrown(), json!([]));
    assert_eq!(engine.value("ada", "locked"), 1);
    assert_eq!(engine.value("ada", "won"), 1);
    assert_eq!(engine.value("ada", "sealed"), digest());
    assert_eq!(engine.value("ada", "hp"), 10);
    assert_eq!(engine.value("bo", "locked"), 0);
    assert_eq!(engine.value("bo", "won"), 0);
    assert_eq!(engine.value("bo", "sealed"), digest());
    assert_eq!(engine.value("bo", "hp"), 10);
    assert_eq!(
        engine.offer("ada", "lock")["blocked"],
        "Requirement not met"
    );
    assert!(engine.offer("bo", "lock").off("blocked"));

    let other = engine.act("bo", "lock", json!({"command_id": "lock-bo"}));
    assert_eq!(other["outcome"]["id"], "resolved");
    assert_eq!(engine.value("bo", "locked"), 1);
    assert_eq!(engine.value("bo", "won"), 1);
    assert_eq!(engine.value("ada", "locked"), 1);
    assert_eq!(engine.value("ada", "won"), 1);
    assert_eq!(engine.sheet("ada")["role"], ADA_ROLE);
    assert_eq!(engine.sheet("bo")["role"], BO_ROLE);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "locked"), 1);
    assert_eq!(restored.value("bo", "locked"), 1);
    assert_eq!(restored.value("ada", "won"), 1);
    assert_eq!(restored.value("bo", "won"), 1);
}

#[test]
fn an_empty_seal_campaign_refuses_before_the_write() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "quorum-win-empty", json!({}));
    assert_eq!(
        engine.offer("ada", "lock")["blocked"],
        "Requirement not met"
    );
    let before = engine.game();
    let empty = denied(|| engine.act("ada", "lock", json!({"command_id": "lock-empty"})));
    assert!(empty.contains("Requirement not met"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.value("ada", "locked"), 0);
    assert_eq!(engine.value("ada", "won"), 0);
    assert_eq!(engine.value("bo", "locked"), 0);
}

#[test]
fn high_drift_refuses_before_the_write() {
    let shelf = &Shelf::new();
    let engine = open(
        shelf,
        "quorum-win-drift",
        json!({
            "sealed": digest(),
            "matching_seals": 2,
            "peeked": 1,
            "max_drift": 2,
            "drift": MAX_DRIFT
        }),
    );
    assert_eq!(
        engine.offer("ada", "lock")["blocked"],
        "Requirement not met"
    );
    let before = engine.game();
    let high = denied(|| engine.act("ada", "lock", json!({"command_id": "lock-drift"})));
    assert!(high.contains("Requirement not met"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.value("ada", "locked"), 0);
    assert_eq!(engine.value("ada", "won"), 0);
    assert_eq!(engine.value("ada", "drift"), MAX_DRIFT);
}
