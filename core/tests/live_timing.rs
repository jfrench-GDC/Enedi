//! Live procedure execution of a before or after window.
//! Rehearsal already pauses on these windows. The procedure executor must
//! pause and resume with the same mechanical result.
use serde_json::{json, Value};

fn document(window: &str, oil: i64) -> Value {
    let prompt = match window {
        "before" => "Play before this step or pass.",
        "after" => "Play after this step or pass.",
        _ => unreachable!(),
    };
    json!({
        "revision": "timing",
        "resources": [
            {"id": "oil", "label": "Oil", "min": 0, "max": 9, "initial": oil, "owner": "personal"},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9, "initial": 7, "owner": "shared"},
            {"id": "stake", "label": "Stake", "min": 0, "max": 9, "initial": 4, "owner": "opponent"}
        ],
        "tracks": [
            {"id": "light", "label": "Light", "min": 0, "max": 6, "initial": 1},
            {"id": "tide", "label": "Tide", "min": 0, "max": 4, "initial": 0}
        ],
        "procedures": [
            {
                "id": "brace",
                "label": "Brace",
                "steps": [{"op": "adjust", "track": "light", "amount": {"lit": 1}}],
                "cost": [{"resource": "oil", "amount": 1}]
            },
            {
                "id": "search",
                "label": "Search",
                "player_action": true,
                "automation_level": "automated",
                "steps": [
                    {
                        "op": "wait",
                        "kind": window,
                        "procedure": "brace",
                        "optional": true,
                        "prompt": prompt
                    },
                    {"op": "condition", "id": "wet", "duration": {"turns": 1}},
                    {"op": "advance", "track": "tide", "amount": {"lit": 1}}
                ]
            }
        ]
    })
}

fn open(window: &str, oil: i64) -> Value {
    // A live session already holds the shared pools and tracks. Personal oil
    // is created for the acting seat when the procedure opens.
    let session = json!({
        "document": document(window, oil),
        "values": {
            "[\"shared\", \"mark\"]": 7,
            "[\"opponent\", \"stake\"]": 4,
            "[\"track\", \"light\"]": 1,
            "[\"track\", \"tide\"]": 0
        }
    })
    .to_string();
    let raw = enedi_core::executor::start(&session, "search", "{}", "ada", "[]", false).unwrap();
    serde_json::from_str(&raw).unwrap()
}

fn answer(paused: &Value, choice: Value) -> Result<Value, String> {
    let session = paused["session"].to_string();
    enedi_core::executor::resume(&session, &choice.to_string(), false)
        .map(|raw| serde_json::from_str(&raw).unwrap())
}

fn cell(result: &Value, key: &str) -> i64 {
    result["values"][key]
        .as_i64()
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn still(result: &Value, oil: i64) {
    assert_eq!(result["status"], "waiting_reaction");
    assert_eq!(cell(result, "[\"ada\", \"oil\"]"), oil);
    assert_eq!(cell(result, "[\"track\", \"light\"]"), 1);
    assert_eq!(cell(result, "[\"track\", \"tide\"]"), 0);
    assert_eq!(cell(result, "[\"shared\", \"mark\"]"), 7);
    assert_eq!(cell(result, "[\"opponent\", \"stake\"]"), 4);
    assert!(result["conditions"].as_array().unwrap().is_empty());
    assert!(result["values"]
        .as_object()
        .unwrap()
        .keys()
        .all(|key| !key.contains("bo")));
}

fn finished(result: &Value, oil: i64, light: i64) {
    assert_eq!(result["status"], "completed");
    assert_eq!(cell(result, "[\"ada\", \"oil\"]"), oil);
    assert_eq!(cell(result, "[\"track\", \"light\"]"), light);
    assert_eq!(cell(result, "[\"track\", \"tide\"]"), 1);
    assert_eq!(cell(result, "[\"shared\", \"mark\"]"), 7);
    assert_eq!(cell(result, "[\"opponent\", \"stake\"]"), 4);
    assert_eq!(result["conditions"][0]["id"], "wet");
    assert_eq!(result["conditions"][0]["owner"], "ada");
    assert!(result["values"]
        .as_object()
        .unwrap()
        .keys()
        .all(|key| !key.contains("bo")));
}

#[test]
fn a_before_or_after_window_pauses_for_play_or_pass() {
    for window in ["before", "after"] {
        let prompt = match window {
            "before" => "Play before this step or pass.",
            "after" => "Play after this step or pass.",
            _ => unreachable!(),
        };
        let paused = open(window, 2);
        still(&paused, 2);
        assert_eq!(paused["waiting"]["window"], window);
        assert_eq!(paused["waiting"]["prompt"], prompt);
        assert_eq!(paused["waiting"]["procedure"], "brace");
        assert_eq!(paused["waiting"]["recipient"], "ada");
        assert_eq!(paused["waiting"]["handles"], json!(["play", "pass"]));
        assert_eq!(
            paused["waiting"]["options"],
            json!([
                {"id": "play", "label": "Play"},
                {"id": "pass", "label": "Pass"}
            ])
        );

        let wrong = answer(&paused, json!({"option": "play", "actor": "bo"}));
        assert_eq!(wrong.unwrap_err(), "Wrong seat");
        let unknown = answer(&paused, json!({"option": "later", "actor": "ada"}));
        assert_eq!(unknown.unwrap_err(), "Unknown option");
        let held = open(window, 2);
        still(&held, 2);

        let ended = enedi_core::executor::apply_command(
            &paused["session"].to_string(),
            &json!({"schema": 1, "type": "end_turn"}).to_string(),
        );
        assert_eq!(
            ended.unwrap_err(),
            "Resolve the open choice before the turn ends"
        );

        let played = answer(&paused, json!({"option": "play", "actor": "ada"})).unwrap();
        let replayed = answer(&paused, json!({"reaction": "play"})).unwrap();
        assert_eq!(played["values"], replayed["values"]);
        assert_eq!(played["conditions"], replayed["conditions"]);
        finished(&played, 1, 2);

        let again = answer(&played, json!({"option": "play", "actor": "ada"})).unwrap();
        finished(&again, 1, 2);

        let passed = answer(&paused, json!({"option": "pass", "actor": "ada"})).unwrap();
        finished(&passed, 2, 1);
        assert!(passed["mutations"].as_array().unwrap().iter().all(|row| {
            row.get("key")
                .and_then(Value::as_array)
                .is_none_or(|key| key.get(1).and_then(Value::as_str) != Some("oil"))
        }));

        let expired = enedi_core::executor::tick(&played["session"].to_string()).unwrap();
        let expired: Value = serde_json::from_str(&expired).unwrap();
        assert!(expired["conditions"].as_array().unwrap().is_empty());
        assert_eq!(cell(&expired, "[\"ada\", \"oil\"]"), 1);
        assert_eq!(cell(&expired, "[\"track\", \"light\"]"), 2);
        assert_eq!(cell(&expired, "[\"track\", \"tide\"]"), 1);
        assert_eq!(cell(&expired, "[\"shared\", \"mark\"]"), 7);
        assert_eq!(cell(&expired, "[\"opponent\", \"stake\"]"), 4);

        let broke = open(window, 0);
        still(&broke, 0);
        let skipped = answer(&broke, json!({"option": "play"})).unwrap();
        finished(&skipped, 0, 1);
        assert!(skipped["trace"].as_array().unwrap().iter().any(|row| {
            row.get("kind").and_then(Value::as_str) == Some("timing")
                && row.get("window").and_then(Value::as_str) == Some(window)
        }));
    }
}

/// The campaign stores the executor session without its document, then puts the
/// document back when the table reopens. Play and pass spend once from that copy.
fn stored_session(paused: &Value) -> String {
    let document = paused["session"]["document"].clone();
    let mut session = paused["session"].clone();
    session.as_object_mut().unwrap().remove("document");
    let encoded = serde_json::to_string(&session).unwrap();
    let mut loaded: Value = serde_json::from_str(&encoded).unwrap();
    assert!(loaded.get("document").is_none());
    if paused["waiting"].is_object() {
        assert_eq!(loaded["pause"]["window"], paused["waiting"]["window"]);
        assert_eq!(loaded["pause"]["recipient"], "ada");
    }
    loaded["document"] = document;
    loaded.to_string()
}

fn campaign_command(session: &str, command: Value) -> Result<Value, String> {
    enedi_core::executor::apply_command(session, &command.to_string())
        .map(|raw| serde_json::from_str(&raw).unwrap())
}

#[test]
fn a_saved_before_or_after_window_resumes_once_after_restart() {
    for window in ["before", "after"] {
        let paused = open(window, 2);
        still(&paused, 2);
        let session = stored_session(&paused);
        let wrong = campaign_command(
            &session,
            json!({"schema": 1, "type": "answer", "choice": {"reaction": "play", "actor": "bo"}}),
        );
        assert_eq!(wrong.unwrap_err(), "Wrong seat");
        let unknown = campaign_command(
            &session,
            json!({"schema": 1, "type": "answer", "choice": {"reaction": "later", "actor": "ada"}}),
        );
        assert_eq!(unknown.unwrap_err(), "Unknown option");
        let ended = campaign_command(&session, json!({"schema": 1, "type": "end_turn"}));
        assert_eq!(
            ended.unwrap_err(),
            "Resolve the open choice before the turn ends"
        );

        let played = campaign_command(
            &session,
            json!({"schema": 1, "type": "answer", "choice": {"reaction": "play"}}),
        )
        .unwrap();
        finished(&played, 1, 2);
        let again = campaign_command(
            &stored_session(&played),
            json!({"schema": 1, "type": "answer", "choice": {"reaction": "play"}}),
        )
        .unwrap();
        finished(&again, 1, 2);

        let passed = campaign_command(
            &session,
            json!({"schema": 1, "type": "answer", "choice": {"reaction": "pass"}}),
        )
        .unwrap();
        finished(&passed, 2, 1);

        let broke = open(window, 0);
        still(&broke, 0);
        let skipped = campaign_command(
            &stored_session(&broke),
            json!({"schema": 1, "type": "answer", "choice": {"reaction": "play"}}),
        )
        .unwrap();
        finished(&skipped, 0, 1);
    }
}

#[test]
fn cancelling_a_before_or_after_window_keeps_the_pause_balances() {
    for window in ["before", "after"] {
        let paused = open(window, 2);
        still(&paused, 2);
        let session = paused["session"].to_string();
        let wrong = campaign_command(
            &session,
            json!({"schema": 1, "type": "cancel", "actor": "bo"}),
        );
        assert_eq!(wrong.unwrap_err(), "Wrong seat");
        let cancelled = campaign_command(
            &session,
            json!({"schema": 1, "type": "cancel", "actor": "ada"}),
        )
        .unwrap();
        assert_eq!(cancelled["status"], "cancelled");
        assert_eq!(cancelled["reason"], "Cancelled");
        assert!(cancelled["waiting"].is_null());
        assert!(cancelled["session"]["pause"].is_null());
        assert_eq!(cell(&cancelled, "[\"ada\", \"oil\"]"), 2);
        assert_eq!(cell(&cancelled, "[\"track\", \"light\"]"), 1);
        assert_eq!(cell(&cancelled, "[\"track\", \"tide\"]"), 0);
        assert_eq!(cell(&cancelled, "[\"shared\", \"mark\"]"), 7);
        assert!(cancelled["conditions"].as_array().unwrap().is_empty());
        assert!(cancelled["outputs"].as_object().unwrap().is_empty());
    }
}
