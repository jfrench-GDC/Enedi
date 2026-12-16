use enedi_core::executor::apply_command;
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
}

#[test]
fn an_unknown_command_is_refused() {
    let err = apply_command(&session(json!({})), r#"{"type":"invent"}"#).expect_err("unknown");
    assert!(err.contains("unknown command"), "{err}");
}
