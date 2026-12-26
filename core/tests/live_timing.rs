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

#[test]
fn requirement_15_nested_windows_protect_the_open_step_and_refuse_stale_replies() {
    let mut doc = document("before", 2);
    doc["procedures"][0]["steps"] = json!([
        {"op": "adjust", "track": "light", "amount": {"lit": 1}},
        {"op": "wait", "kind": "reaction", "procedure": "signal", "optional": false}
    ]);
    doc["procedures"][1]["steps"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "op": "wait", "kind": "after", "procedure": "signal"
        }));
    doc["procedures"].as_array_mut().unwrap().push(json!({
        "id": "signal", "label": "Signal", "player_action": true,
        "steps": [{"op": "adjust", "track": "light", "amount": {"lit": 1}}]
    }));
    let state = json!({
        "document": doc,
        "values": {"[\"track\", \"light\"]": 1, "[\"track\", \"tide\"]": 0}
    });
    let before = campaign_command(
        &state.to_string(),
        json!({"schema": 1, "type": "play", "actor": "ada", "procedure": "search"}),
    )
    .unwrap();
    assert_eq!(before["waiting"]["window"], "before");
    let outer_epoch = before["waiting"]["prompt_epoch"].clone();
    let reaction = campaign_command(
        &stored_session(&before),
        json!({"schema": 1, "type": "answer", "actor": "ada",
               "choice": {"option": "play"}, "prompt_epoch": outer_epoch}),
    )
    .unwrap();
    assert_eq!(reaction["waiting"]["procedure"], "signal");
    assert_eq!(reaction["session"]["frames"].as_array().unwrap().len(), 2);
    assert_eq!(cell(&reaction, "[\"ada\", \"oil\"]"), 1);
    assert_eq!(cell(&reaction, "[\"track\", \"light\"]"), 2);
    assert_eq!(cell(&reaction, "[\"track\", \"tide\"]"), 0);

    let suspended = stored_session(&reaction);
    for (command, reason) in [
        (
            json!({"type": "answer", "actor": "bo", "choice": {"option": "signal", "actor": "ada"}}),
            "Wrong seat",
        ),
        (
            json!({"type": "answer", "actor": "ada", "choice": "signal", "prompt_epoch": outer_epoch}),
            "That decision is no longer open",
        ),
        (
            json!({"type": "answer", "actor": "ada", "choice": "search"}),
            "Unknown option",
        ),
        (
            json!({"type": "answer", "actor": "ada", "choice": "pass"}),
            "Unknown option",
        ),
        (
            json!({"type": "play", "actor": "ada", "procedure": "signal"}),
            "Resolve the open choice before another action",
        ),
    ] {
        let mut command = command;
        command["schema"] = json!(1);
        assert_eq!(campaign_command(&suspended, command).unwrap_err(), reason);
    }

    let after = campaign_command(
        &suspended,
        json!({"schema": 1, "type": "answer", "actor": "ada", "choice": "signal"}),
    )
    .unwrap();
    assert_eq!(after["waiting"]["window"], "after");
    assert_eq!(cell(&after, "[\"track\", \"light\"]"), 3);
    assert_eq!(cell(&after, "[\"track\", \"tide\"]"), 1);

    let pass = json!({"schema": 1, "id": "pass-after", "type": "answer", "actor": "ada",
                      "choice": "pass", "prompt_epoch": after["waiting"]["prompt_epoch"]});
    let complete = campaign_command(&stored_session(&after), pass.clone()).unwrap();
    assert_eq!(complete["status"], "completed");
    assert_eq!(cell(&complete, "[\"track\", \"light\"]"), 3);
    assert_eq!(cell(&complete, "[\"ada\", \"oil\"]"), 1);
    let mut reload = complete["session"].clone();
    reload["command_log"] = complete["command_log"].clone();
    let duplicate = campaign_command(&reload.to_string(), pass).unwrap();
    assert_eq!(duplicate["duplicate"], true);
    assert_eq!(duplicate["receipt"], complete["receipt"]);
}

#[test]
fn requirement_15_listeners_order_by_priority_without_reopening_committed_value() {
    let session = json!({
        "document": {
            "revision": "priority-listeners",
            "procedures": [{
                "id": "judge", "label": "Judge",
                "steps": [
                    {"op": "set", "name": "score", "value": {"lit": 5}},
                    {"op": "set", "name": "seen", "value": {"ref": "score"}}
                ],
                "outputs": [
                    {"name": "score", "type": "number"},
                    {"name": "seen", "type": "number"}
                ]
            }]
        }
    });
    let mut listeners = vec![
        json!({"id": "late-rewrite", "stage": "after", "set": 99}),
        json!({"id": "optional", "stage": "before", "mandatory": false, "priority": 50, "add": 3}),
        json!({"id": "low", "stage": "before", "priority": 1, "add": 1}),
        json!({"id": "high", "stage": "before", "priority": 2, "add": 2}),
        json!({"id": "passed", "stage": "before", "priority": 0, "pass": true, "add": 99}),
    ];
    let resolve = |listeners| {
        campaign_command(
            &session.to_string(),
            json!({"schema": 1, "type": "play", "actor": "ada",
                   "procedure": "judge", "listeners": listeners}),
        )
        .unwrap()
    };
    let ordered = resolve(listeners.clone());
    listeners.reverse();
    assert_eq!(resolve(listeners)["settled"], ordered["settled"]);
    assert_eq!(ordered["outputs"]["score"], 5);
    assert_eq!(ordered["outputs"]["seen"], 11);
    assert_eq!(ordered["settled"]["value"], 11);
    let trace = ordered["settled"]["trace"].as_array().unwrap();
    let decisions: Vec<&Value> = trace
        .iter()
        .filter(|row| row["stage"] == "before")
        .collect();
    assert_eq!(
        decisions,
        vec![
            &json!({"stage": "before", "id": "high", "delta": 7}),
            &json!({"stage": "before", "id": "low", "delta": 8}),
            &json!({"stage": "before", "id": "passed", "passed": true, "uses": 0}),
            &json!({"stage": "before", "id": "optional", "delta": 11}),
        ]
    );
    assert!(
        trace.contains(&json!({"stage": "after", "id": "late-rewrite", "refused": "committed"}))
    );
}

fn simultaneous_document() -> Value {
    json!({
        "revision": "together",
        "resources": [],
        "tracks": [{"id": "tide", "label": "Tide", "min": 0, "max": 4, "initial": 0}],
        "procedures": [{
            "id": "vote",
            "label": "Vote",
            "player_action": true,
            "automation_level": "automated",
            "steps": [
                {
                    "op": "choice",
                    "participants": ["ada", "bo"],
                    "options": [
                        {"id": "yes", "label": "Yes"},
                        {"id": "no", "label": "No"}
                    ],
                    "as": "votes",
                    "prompt": "Choose at the same time."
                },
                {"op": "advance", "track": "tide", "amount": {"lit": 1}}
            ]
        }]
    })
}

#[test]
fn requirement_15_simultaneous_seats_answer_in_either_order() {
    let session = json!({
        "document": simultaneous_document(),
        "values": {"[\"track\", \"tide\"]": 0}
    })
    .to_string();
    let paused: Value = serde_json::from_str(
        &enedi_core::executor::start(&session, "vote", "{}", "ada", "[]", false).unwrap(),
    )
    .unwrap();
    assert_eq!(paused["status"], "waiting_choice");
    assert_eq!(paused["waiting"]["participants"], json!(["ada", "bo"]));
    assert_eq!(paused["waiting"]["answers"], json!({}));
    assert_eq!(cell(&paused, "[\"track\", \"tide\"]"), 0);

    let foreign = answer(&paused, json!({"option": "yes", "actor": "cy"}));
    assert_eq!(foreign.unwrap_err(), "Wrong seat");
    assert_eq!(paused["waiting"]["answers"], json!({}));

    let first = answer(&paused, json!({"option": "yes", "actor": "bo"})).unwrap();
    assert_eq!(first["status"], "waiting_choice");
    assert_eq!(first["waiting"]["answers"]["bo"], "yes");
    assert!(first["waiting"]["answers"].get("ada").is_none());
    assert_eq!(cell(&first, "[\"track\", \"tide\"]"), 0);

    let again = answer(&first, json!({"option": "no", "actor": "bo"}));
    assert_eq!(again.unwrap_err(), "That seat already answered");
    assert_eq!(first["waiting"]["answers"]["bo"], "yes");

    let saved = first["session"].to_string();
    let finished = enedi_core::executor::resume(
        &saved,
        &json!({"option": "no", "actor": "ada"}).to_string(),
        false,
    )
    .unwrap();
    let finished: Value = serde_json::from_str(&finished).unwrap();
    assert_eq!(finished["status"], "completed");
    assert_eq!(cell(&finished, "[\"track\", \"tide\"]"), 1);

    let reverse_first = answer(&paused, json!({"option": "no", "actor": "ada"})).unwrap();
    assert_eq!(reverse_first["waiting"]["answers"]["ada"], "no");
    let reverse = answer(&reverse_first, json!({"option": "yes", "actor": "bo"})).unwrap();
    assert_eq!(reverse["status"], "completed");
    assert_eq!(cell(&reverse, "[\"track\", \"tide\"]"), 1);
}

#[test]
fn requirement_15_simultaneous_answer_refuses_a_stale_or_foreign_reply() {
    let session = json!({
        "document": simultaneous_document(),
        "values": {"[\"track\", \"tide\"]": 0}
    })
    .to_string();
    let paused: Value = serde_json::from_str(
        &enedi_core::executor::start(&session, "vote", "{}", "ada", "[]", false).unwrap(),
    )
    .unwrap();
    let stored = {
        let mut loaded = paused["session"].clone();
        loaded["document"] = simultaneous_document();
        loaded.to_string()
    };
    let wrong = campaign_command(
        &stored,
        json!({"schema": 1, "type": "answer", "actor": "cy", "choice": {"option": "yes", "actor": "cy"}}),
    );
    assert_eq!(wrong.unwrap_err(), "Wrong seat");
    let play = campaign_command(
        &stored,
        json!({"schema": 1, "type": "play", "actor": "ada", "procedure": "vote"}),
    );
    assert_eq!(
        play.unwrap_err(),
        "Resolve the open choice before another action"
    );
    let first = campaign_command(
        &stored,
        json!({
            "schema": 1, "type": "answer", "actor": "ada",
            "decision_id": paused["waiting"]["decision_id"],
            "prompt_epoch": paused["waiting"]["prompt_epoch"],
            "choice": {"option": "yes", "actor": "ada"}
        }),
    )
    .unwrap();
    assert_eq!(first["status"], "waiting_choice");
    let stale = campaign_command(
        &{
            let mut loaded = first["session"].clone();
            loaded["document"] = simultaneous_document();
            loaded.to_string()
        },
        json!({
            "schema": 1, "type": "answer", "actor": "bo",
            "decision_id": "d-missing",
            "choice": {"option": "no", "actor": "bo"}
        }),
    );
    assert_eq!(stale.unwrap_err(), "That decision is no longer open");
    assert_eq!(first["waiting"]["answers"]["ada"], "yes");
    assert_eq!(cell(&first, "[\"track\", \"tide\"]"), 0);
}
