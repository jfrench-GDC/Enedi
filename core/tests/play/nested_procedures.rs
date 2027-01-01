//! A helper keeps its outputs, captures, and branch, and the caller can read the return.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

fn set(name: &str, kind: &str, value: &Value) -> Value {
    json!({"op": "set", "name": name, "type": kind, "value": value})
}

fn pair(
    helper_steps: &Value,
    caller_steps: &Value,
    helper_outputs: &Value,
    caller_outputs: &Value,
    helper_extra: Value,
) -> Value {
    let mut helper = construct(
        "helper",
        "Helper",
        helper_steps.clone(),
        json!({"outputs": helper_outputs}),
    );
    helper.update(&helper_extra);
    let caller = construct(
        "caller",
        "Caller",
        caller_steps.clone(),
        json!({"outputs": caller_outputs}),
    );
    document(json!([caller, helper]), json!({"revision": "nested"}))
}

#[test]
fn the_caller_reads_the_helper_return() {
    let doc = pair(
        &json!([
            set("n", "number", &json!({"lit": 7})),
            {
                "op": "branch",
                "when": {"calc": "eq", "of": [{"ref": "n"}, {"lit": 7}]},
                "then": [set("success", "boolean", &json!({"lit": true, "type": "boolean"}))],
                "else": [set("success", "boolean", &json!({"lit": false, "type": "boolean"}))]
            },
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6},
            set("face", "number", &json!({"read": "die", "reading": "sum"}))
        ]),
        &json!([
            set("success", "boolean", &json!({"lit": false, "type": "boolean"})),
            set("n", "number", &json!({"lit": 1})),
            {"op": "call", "procedure": "helper"},
            set("seen", "boolean", &json!({"ref": "success"})),
            set("got", "number", &json!({"ref": "n"})),
            set("got_face", "number", &json!({"ref": "face"})),
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "against": {"lit": 1}}
        ]),
        &json!([
            {"name": "success", "type": "boolean"},
            {"name": "n", "type": "number"},
            {"name": "face", "type": "number"}
        ]),
        &json!([
            {"name": "seen", "type": "boolean"},
            {"name": "got", "type": "number"},
            {"name": "got_face", "type": "number"}
        ]),
        json!({}),
    );
    assert!(!diagnose(&doc).truthy());
    let result = run(&doc, "caller", json!({}), json!({"force": {"die": [6, 1]}}));
    assert_eq!(
        result["outputs"],
        json!({"seen": true, "got": 7, "got_face": 6})
    );
    assert_eq!(result["captures"]["die"]["faces"], json!([1]));
    assert_eq!(result["captures"]["helper.die.1"]["faces"], json!([6]));
    let helper = result["session"]["projection"]
        .rows()
        .iter()
        .find(|row| row.get_or("outputs", json!({}))["face"] == 6)
        .unwrap()
        .clone();
    assert_eq!(
        helper["outputs"],
        json!({"success": true, "n": 7, "face": 6})
    );
    assert_eq!(helper["captures"]["die"]["faces"], json!([6]));
}

#[test]
fn a_helper_branch_uses_its_own_value() {
    let doc = pair(
        &json!([
            set("n", "number", &json!({"lit": 7})),
            {
                "op": "branch",
                "when": {"calc": "eq", "of": [{"ref": "n"}, {"lit": 7}]},
                "then": [set("band", "number", &json!({"lit": 1}))],
                "else": [set("band", "number", &json!({"lit": 0}))]
            }
        ]),
        &json!([
            set("n", "number", &json!({"lit": 1})),
            {"op": "call", "procedure": "helper"},
            set("got_band", "number", &json!({"ref": "band"})),
            {
                "op": "branch",
                "when": {"calc": "eq", "of": [{"ref": "n"}, {"lit": 7}]},
                "then": [set("caller_band", "number", &json!({"lit": 1}))],
                "else": [set("caller_band", "number", &json!({"lit": 0}))]
            }
        ]),
        &json!([{"name": "n", "type": "number"}, {"name": "band", "type": "number"}]),
        &json!([
            {"name": "got_band", "type": "number"},
            {"name": "caller_band", "type": "number"}
        ]),
        json!({}),
    );
    assert!(!diagnose(&doc).truthy());
    let result = run(&doc, "caller", json!({}), json!({}));
    assert_eq!(result["outputs"], json!({"got_band": 1, "caller_band": 1}));
    let helper = result["session"]["projection"]
        .rows()
        .iter()
        .find(|row| row.get_or("outputs", json!({})).has("band"))
        .map(|row| row["outputs"].clone())
        .unwrap();
    assert_eq!(helper, json!({"n": 7, "band": 1}));
}

#[test]
fn a_helper_does_not_borrow_an_undeclared_caller_local() {
    let doc = pair(
        &json!([
            {
                "op": "branch",
                "when": {"calc": "eq", "of": [{"ref": "n"}, {"lit": 1}]},
                "then": [set("band", "number", &json!({"lit": 1}))],
                "else": [set("band", "number", &json!({"lit": 0}))]
            }
        ]),
        &json!([set("n", "number", &json!({"lit": 1})), {"op": "call", "procedure": "helper"}]),
        &json!([{"name": "band", "type": "number"}]),
        &json!([]),
        json!({}),
    );
    assert!(diagnose(&doc).truthy());
    let caught = denied(|| run(&doc, "caller", json!({}), json!({})));
    assert!(caught.contains("missing reference n"));
}

/// 07. A helper returns its own result, and a manual helper stays suspended until continue.
#[test]
fn a_manual_helper_keeps_its_output_until_someone_continues() {
    let doc = pair(
        &json!([set("n", "number", &json!({"lit": 7}))]),
        &json!([
            {"op": "call", "procedure": "helper"},
            set("got", "number", &json!({"ref": "n"}))
        ]),
        &json!([{"name": "n", "type": "number"}]),
        &json!([{"name": "got", "type": "number"}]),
        json!({"automation_level": "manual"}),
    );
    assert!(!diagnose(&doc).truthy());
    let paused = run(&doc, "caller", json!({}), json!({}));
    assert_eq!(paused["status"], "waiting_choice");
    assert!(!paused["reason"].or("").has("External decision"));
    let done = call("resume", json!([paused["session"], {"option": "proceed"}]));
    assert_eq!(done["status"], "completed");
    assert_eq!(done["outputs"]["got"], 7);
    let helper = done["session"]["projection"]
        .rows()
        .iter()
        .find(|row| row.get_or("outputs", json!({}))["n"] == 7)
        .map(|row| row["outputs"].clone())
        .unwrap();
    assert_eq!(helper, json!({"n": 7}));
}
