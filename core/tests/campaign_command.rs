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
fn an_unknown_command_is_refused() {
    let err = apply_command(&session(json!({})), r#"{"type":"invent"}"#).expect_err("unknown");
    assert!(err.contains("unknown command"), "{err}");
}
