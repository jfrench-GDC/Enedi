use enedi_core::executor::{apply_command, complete_command, resume};
use serde_json::json;

fn session(extra: serde_json::Value) -> String {
    let mut body = json!({"document": {"procedures": []}});
    for (key, value) in extra.as_object().unwrap() {
        body[key] = value.clone();
    }
    body.to_string()
}

#[test]
fn end_turn_expires_a_one_turn_condition_and_names_the_command() {
    let out = apply_command(
        &session(json!({
            "conditions": [{
                "id": "frightened",
                "owner": "pc",
                "duration": {"turns": 1}
            }]
        })),
        r#"{"type":"end_turn"}"#,
    )
    .expect("end turn");
    let body: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(body["command"], "end_turn");
    assert_eq!(body["receipt"]["expired"], json!(["frightened"]));
    assert_eq!(body["conditions"], json!([]));
}

#[test]
fn end_turn_refuses_an_open_pause() {
    let err = apply_command(
        &session(json!({"pause": {"kind": "choice", "participant": "player"}})),
        r#"{"type":"end_turn"}"#,
    )
    .expect_err("paused");
    assert!(err.contains("open choice"), "{err}");
}

#[test]
fn play_runs_the_named_procedure_and_names_the_command() {
    let out = apply_command(
        &session(json!({
            "document": {
                "procedures": [{
                    "id": "mark",
                    "steps": [{
                        "op": "set",
                        "name": "note",
                        "type": "boolean",
                        "value": {"lit": true}
                    }]
                }]
            }
        })),
        r#"{"type":"play","procedure":"mark","actor":"pc","inputs":{}}"#,
    )
    .expect("play");
    let body: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(body["command"], "play");
    assert_eq!(body["status"], "completed");
    assert_eq!(body["receipt"]["command"], "play");
    assert_eq!(body["receipt"]["status"], "completed");
    assert_eq!(body["receipt"]["resolution"]["id"], "resolved");
    assert!(body["receipt"]["state"]["done_procs"].is_array());
}

#[test]
fn play_reports_a_boolean_success_on_the_receipt() {
    let out = apply_command(
        &session(json!({
            "document": {
                "procedures": [{
                    "id": "mark",
                    "outputs": [{"name": "success", "type": "boolean"}],
                    "steps": [{
                        "op": "set",
                        "name": "success",
                        "type": "boolean",
                        "value": {"lit": true}
                    }]
                }]
            }
        })),
        r#"{"type":"play","procedure":"mark","actor":"pc","inputs":{}}"#,
    )
    .expect("play");
    let body: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(body["receipt"]["resolution"]["id"], "success");
    assert_eq!(body["receipt"]["resolution"]["hit"], true);
}

#[test]
fn play_refuses_a_fact_the_scenario_does_not_hold() {
    let session = session(json!({
        "document": {
            "procedures": [{
                "id": "learn",
                "steps": [{
                    "op": "emit",
                    "for": "scenario",
                    "event": "learn",
                    "payload": {"fact": "map"}
                }]
            }]
        }
    }));
    let err = apply_command(
        &session,
        r#"{"type":"play","procedure":"learn","actor":"pc","inputs":{},"facts":[]}"#,
    )
    .expect_err("unknown fact");
    assert!(err.contains("Missing scenario fact"), "{err}");
    let out = apply_command(
        &session,
        r#"{"type":"play","procedure":"learn","actor":"pc","inputs":{},"facts":["map"]}"#,
    )
    .expect("known fact");
    let body: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(body["receipt"]["grants"], json!(["map"]));
}

#[test]
fn an_unknown_command_is_refused() {
    let err = apply_command(&session(json!({})), r#"{"type":"invent"}"#).expect_err("unknown");
    assert!(err.contains("unknown command"), "{err}");
}

#[test]
fn an_external_roll_refuses_an_illegal_die_before_it_pauses() {
    let err = apply_command(
        &session(json!({
            "external_roller": true,
            "document": {
                "procedures": [{
                    "id": "cast",
                    "steps": [{"op": "roll", "count": {"lit": 0}, "sides": 6}]
                }]
            }
        })),
        r#"{"type":"play","procedure":"cast","actor":"pc","inputs":{}}"#,
    )
    .expect_err("illegal die");
    assert!(err.contains("Invalid action dice"), "{err}");
}

#[test]
fn a_finished_roll_keeps_its_faces_on_the_receipt() {
    let paused = apply_command(
        &session(json!({
            "external_roller": true,
            "document": {
                "procedures": [{
                    "id": "cast",
                    "steps": [{"op": "roll", "sides": 6}]
                }]
            }
        })),
        r#"{"type":"play","procedure":"cast","actor":"pc","inputs":{}}"#,
    )
    .expect("pause");
    let waiting: serde_json::Value = serde_json::from_str(&paused).unwrap();
    assert_eq!(waiting["status"], "waiting_roll");
    let continued = resume(&paused, r#"{"faces":[4]}"#, false).expect("faces");
    let out = complete_command(
        &continued,
        r#"{"type":"play","rolls":[{"sides":6,"faces":[4]}]}"#,
    )
    .expect("stamp");
    let body: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(body["status"], "completed");
    assert_eq!(
        body["receipt"]["rolls"],
        json!([{"sides": 6, "faces": [4]}])
    );
    assert_eq!(body["receipt"]["resolution"]["id"], "resolved");
}
