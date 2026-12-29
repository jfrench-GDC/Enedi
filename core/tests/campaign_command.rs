use enedi_core::executor::{apply_command, complete_command, replay_logged, resume};
use serde_json::json;

fn submit(session: &str, command: &str) -> Result<String, String> {
    let mut value: serde_json::Value = serde_json::from_str(command).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .entry("schema")
        .or_insert(json!(1));
    apply_command(session, &value.to_string())
}

fn finish(body: &str, command: &str) -> Result<String, String> {
    let mut value: serde_json::Value = serde_json::from_str(command).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .entry("schema")
        .or_insert(json!(1));
    complete_command(body, &value.to_string())
}

fn session(extra: serde_json::Value) -> String {
    let mut body = json!({"document": {"procedures": []}});
    for (key, value) in extra.as_object().unwrap() {
        body[key] = value.clone();
    }
    body.to_string()
}

#[test]
fn end_turn_expires_a_one_turn_condition_and_names_the_command() {
    let out = submit(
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
    let err = submit(
        &session(json!({"pause": {"kind": "choice", "participant": "player"}})),
        r#"{"type":"end_turn"}"#,
    )
    .expect_err("paused");
    assert!(err.contains("open choice"), "{err}");
}

#[test]
fn play_runs_the_named_procedure_and_names_the_command() {
    let out = submit(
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
    let out = submit(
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
fn named_object_facts_satisfy_an_available_fact_guard() {
    let session = session(json!({
        "document": {
            "facts": [{"id": "harbour-mark", "label": "Harbour mark", "type": "fact"}],
            "procedures": [{
                "id": "recall",
                "available": {"fact": "harbour-mark"},
                "outputs": [{"name": "ok", "type": "boolean"}],
                "steps": [{
                    "op": "set",
                    "name": "ok",
                    "type": "boolean",
                    "value": {"lit": true}
                }]
            }]
        },
        "facts": [{"id": "harbour-mark", "label": "Harbour mark", "type": "fact"}]
    }));
    let out = submit(
        &session,
        r#"{"type":"play","procedure":"recall","actor":"pc","inputs":{}}"#,
    )
    .expect("a named fact satisfies the guard");
    let body: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(body["status"], "completed", "{body}");
    assert_eq!(body["outputs"]["ok"], true, "{body}");

    let missing = session_without_fact();
    let refused = submit(
        &missing,
        r#"{"type":"play","procedure":"recall","actor":"pc","inputs":{}}"#,
    )
    .expect("missing fact is a refusal, not a crash");
    let refused: serde_json::Value = serde_json::from_str(&refused).unwrap();
    assert_eq!(refused["status"], "refused", "{refused}");
}

fn session_without_fact() -> String {
    session(json!({
        "document": {
            "facts": [{"id": "harbour-mark", "label": "Harbour mark", "type": "fact"}],
            "procedures": [{
                "id": "recall",
                "available": {"fact": "harbour-mark"},
                "outputs": [{"name": "ok", "type": "boolean"}],
                "steps": [{
                    "op": "set",
                    "name": "ok",
                    "type": "boolean",
                    "value": {"lit": true}
                }]
            }]
        },
        "facts": []
    }))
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
    let err = submit(
        &session,
        r#"{"type":"play","procedure":"learn","actor":"pc","inputs":{},"facts":[]}"#,
    )
    .expect_err("unknown fact");
    assert!(err.contains("Missing scenario fact"), "{err}");
    let out = submit(
        &session,
        r#"{"type":"play","procedure":"learn","actor":"pc","inputs":{},"facts":["map"]}"#,
    )
    .expect("known fact");
    let body: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(body["receipt"]["grants"], json!(["map"]));
}

#[test]
fn an_unknown_command_is_refused() {
    let err = submit(&session(json!({})), r#"{"type":"invent"}"#).expect_err("unknown");
    assert!(err.contains("unknown command"), "{err}");
}

#[test]
fn an_external_roll_refuses_an_illegal_die_before_it_pauses() {
    let err = submit(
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
    let paused = submit(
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
    let out = finish(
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
    assert_eq!(body["receipt"]["schema"], 1);
}

#[test]
fn a_repeated_command_does_not_tick_again_and_a_changed_payload_conflicts() {
    let started = session(json!({
        "conditions": [{
            "id": "frightened",
            "owner": "pc",
            "duration": {"turns": 2}
        }]
    }));
    let command = r#"{"schema":1,"id":"same-turn","type":"end_turn"}"#;
    let first: serde_json::Value =
        serde_json::from_str(&submit(&started, command).expect("first")).unwrap();
    assert_eq!(first["receipt"]["schema"], 1);
    assert_eq!(first["receipt"]["id"], "same-turn");
    assert_eq!(first["conditions"][0]["duration"]["turns"], 1);
    let mut again: serde_json::Value = serde_json::from_str(&started).unwrap();
    again["conditions"] = first["conditions"].clone();
    again["command_log"] = first["command_log"].clone();
    let second: serde_json::Value =
        serde_json::from_str(&submit(&again.to_string(), command).expect("retry")).unwrap();
    assert_eq!(second["duplicate"], true);
    assert_eq!(second["conditions"][0]["duration"]["turns"], 1);
    let conflict = submit(
        &again.to_string(),
        r#"{"schema":1,"id":"same-turn","type":"end_turn","note":"other"}"#,
    )
    .expect_err("conflict");
    assert!(conflict.contains("payload conflict"), "{conflict}");
}

#[test]
fn an_earlier_command_survives_a_later_one_in_the_session_they_share() {
    let run = |session: &str, id: &str| -> serde_json::Value {
        let command = json!({"schema": 1, "id": id, "type": "end_turn"});
        let reply = submit(session, &command.to_string()).unwrap();
        let mut reply: serde_json::Value = serde_json::from_str(&reply).unwrap();
        // The host that keeps the session keeps the log in it.
        reply["session"]["command_log"] = reply["command_log"].clone();
        reply
    };
    let first = run(&session(json!({})), "one");
    let second = run(&first["session"].to_string(), "two");
    let log = &second["session"]["command_log"];
    assert_eq!(log["one"]["seq"], 1);
    assert_eq!(log["two"]["seq"], 2);
    let retried = run(&second["session"].to_string(), "one");
    assert_eq!(retried["duplicate"], true);
}

#[test]
fn a_rebuilt_view_and_host_context_do_not_change_request_identity() {
    let started = session(json!({
        "document": {
            "procedures": [{
                "id": "gain",
                "player_action": true,
                "steps": [{"op": "set", "name": "note", "type": "boolean", "value": {"lit": true}}]
            }]
        }
    }));
    let view = json!({
        "actor": "pc",
        "kind": "pc",
        "present": true,
        "alive": true,
        "ended": false,
        "procedures": [{
            "id": "gain",
            "label": "Gain",
            "player_action": true,
            "steps": [{"op": "set", "name": "note", "type": "boolean", "value": {"lit": true}}]
        }],
        "resources": {},
        "values": {"light": 0},
        "tracks": {},
        "zones": {},
        "profile": {},
        "known_facts": [],
        "scenario_facts": [],
        "done_procs": [],
        "captured_at": "2020-01-01T00:00:00Z"
    });
    let first_command = json!({
        "schema": 1,
        "id": "gain-1",
        "type": "play",
        "procedure": "gain",
        "actor": "pc",
        "inputs": {"actor": "pc"},
        "view": view,
        "listeners": [],
        "break_after_pay": false,
        "facts": [],
        "ts": "2020-01-01T00:00:00Z"
    });
    let first: serde_json::Value =
        serde_json::from_str(&submit(&started, &first_command.to_string()).expect("first"))
            .unwrap();
    assert_eq!(first["status"], "completed");
    let mut again: serde_json::Value = serde_json::from_str(&started).unwrap();
    again["command_log"] = first["command_log"].clone();
    let mut rebuilt = view.clone();
    rebuilt["values"] = json!({"light": 1});
    rebuilt["captured_at"] = json!("2026-12-17T00:42:00Z");
    rebuilt["alive"] = json!(false);
    let retry = json!({
        "schema": 1,
        "id": "gain-1",
        "type": "play",
        "procedure": "gain",
        "actor": "pc",
        "inputs": {"actor": "pc"},
        "view": rebuilt,
        "listeners": ["other"],
        "break_after_pay": true,
        "facts": ["map"],
        "ts": "2026-12-17T00:42:00Z",
        "updated_at": "2026-12-17T00:42:00Z"
    });
    let second: serde_json::Value =
        serde_json::from_str(&submit(&again.to_string(), &retry.to_string()).expect("retry"))
            .unwrap();
    assert_eq!(second["duplicate"], true);
    assert_eq!(second["status"], "completed");
    let conflict = submit(
        &again.to_string(),
        &json!({
            "schema": 1,
            "id": "gain-1",
            "type": "play",
            "procedure": "mark",
            "actor": "pc",
            "inputs": {"actor": "pc"},
            "view": view
        })
        .to_string(),
    )
    .expect_err("conflict");
    assert!(conflict.contains("payload conflict"), "{conflict}");
}

fn light_view(balance: i64) -> serde_json::Value {
    let mut values = serde_json::Map::new();
    values.insert("[\"pc\", \"light\"]".into(), json!(balance));
    json!({
        "actor": "pc",
        "kind": "pc",
        "present": true,
        "alive": true,
        "ended": false,
        "procedures": [{
            "id": "spend",
            "label": "Spend",
            "player_action": true,
            "inputs": [{"name": "light", "type": "number"}],
            "outputs": [{"name": "seen", "type": "number"}],
            "cost": [{"resource": "light", "amount": 1}],
            "steps": [{
                "op": "set",
                "name": "seen",
                "type": "number",
                "value": {"ref": "input.light"}
            }]
        }],
        "resources": {"light": {"label": "Light", "min": 0, "max": 2, "owner": "personal"}},
        "values": values,
        "tracks": {},
        "profile": {},
        "known_facts": [],
        "scenario_facts": [],
        "done_procs": []
    })
}

fn spend_command(balance: i64, stake: i64, procedure: &str) -> serde_json::Value {
    json!({
        "schema": 1,
        "id": "spend-1",
        "type": "play",
        "procedure": procedure,
        "actor": "pc",
        "inputs": {"actor": "pc", "light": balance, "stake": stake},
        "view": light_view(balance)
    })
}

#[test]
fn a_refilled_resource_input_is_the_same_request() {
    let started = session(json!({
        "document": {
            "resources": [{
                "id": "light",
                "label": "Light",
                "initial": 2,
                "min": 0,
                "max": 2,
                "owner": "personal"
            }],
            "procedures": [{
                "id": "spend",
                "player_action": true,
                "inputs": [{"name": "light", "type": "number"}],
                "outputs": [{"name": "seen", "type": "number"}],
                "cost": [{"resource": "light", "amount": 1}],
                "steps": [{
                    "op": "set",
                    "name": "seen",
                    "type": "number",
                    "value": {"ref": "input.light"}
                }]
            }, {
                "id": "mark",
                "player_action": true,
                "steps": [{
                    "op": "set",
                    "name": "note",
                    "type": "boolean",
                    "value": {"lit": true}
                }]
            }]
        }
    }));
    let first: serde_json::Value = serde_json::from_str(
        &submit(&started, &spend_command(2, 3, "spend").to_string()).expect("first spend"),
    )
    .unwrap();
    assert_eq!(first["status"], "completed");
    assert_eq!(first["outputs"]["seen"], json!(2));
    assert_eq!(first["values"]["[\"pc\", \"light\"]"], json!(1));
    let mut again = first["session"].clone();
    again["command_log"] = first["command_log"].clone();
    let second: serde_json::Value = serde_json::from_str(
        &submit(
            &again.to_string(),
            &spend_command(1, 3, "spend").to_string(),
        )
        .expect("retry"),
    )
    .unwrap();
    assert_eq!(second["duplicate"], true);
    assert_eq!(second["status"], "completed");
    assert_eq!(
        second["receipt"]["state"]["values"]["[\"pc\", \"light\"]"],
        json!(1),
        "the stored result still shows the first spend"
    );
    assert_ne!(
        second.pointer("/values/[\"pc\", \"light\"]"),
        Some(&json!(0)),
        "a retry must not spend again"
    );
    let stake = submit(
        &again.to_string(),
        &spend_command(1, 9, "spend").to_string(),
    )
    .expect_err("different stake");
    assert!(stake.contains("payload conflict"), "{stake}");
    let procedure = submit(&again.to_string(), &spend_command(1, 3, "mark").to_string())
        .expect_err("different procedure");
    assert!(procedure.contains("payload conflict"), "{procedure}");
}

// R2. Schema 1 is required. Schema 2 is refused.
#[test]
fn command_schema_is_required_and_unknown_versions_are_refused() {
    let missing = apply_command(&session(json!({})), r#"{"type":"end_turn"}"#).expect_err("bare");
    assert!(missing.contains("schema 1 is required"), "{missing}");
    let future = apply_command(&session(json!({})), r#"{"schema":2,"type":"end_turn"}"#)
        .expect_err("future");
    assert!(future.contains("unsupported command schema"), "{future}");
}

#[test]
fn play_asks_rust_whether_the_seat_can_afford_the_action() {
    let view = json!({
        "actor": "pc",
        "kind": "pc",
        "present": true,
        "alive": false,
        "ended": false,
        "procedures": [{
            "id": "search",
            "label": "Search",
            "player_action": true,
            "cost": [{"resource": "light", "amount": 1}],
            "steps": [{"op": "set", "name": "note", "type": "boolean", "value": {"lit": true}}]
        }],
        "resources": {"light": {"label": "Light", "min": 0}},
        "values": {"[\"pc\", \"light\"]": 0},
        "tracks": {},
        "zones": {},
        "profile": {},
        "known_facts": [],
        "scenario_facts": [],
        "done_procs": []
    });
    let dead = submit(
        &session(json!({})),
        &json!({"type": "play", "procedure": "search", "actor": "pc", "inputs": {}, "view": view})
            .to_string(),
    )
    .expect_err("dead");
    assert!(dead.contains("Actor unavailable"), "{dead}");
    let mut broke = json!({
        "actor": "pc",
        "kind": "pc",
        "present": true,
        "alive": true,
        "ended": false,
        "procedures": [{
            "id": "search",
            "label": "Search",
            "player_action": true,
            "cost": [{"resource": "light", "amount": 1}],
            "steps": [{"op": "set", "name": "note", "type": "boolean", "value": {"lit": true}}]
        }],
        "resources": {"light": {"label": "Light", "min": 0}},
        "values": {"[\"pc\", \"light\"]": 0},
        "tracks": {},
        "zones": {},
        "profile": {},
        "known_facts": [],
        "scenario_facts": [],
        "done_procs": []
    });
    let poor = submit(
        &session(json!({})),
        &json!({"type": "play", "procedure": "search", "actor": "pc", "inputs": {}, "view": broke.clone()}).to_string(),
    )
    .expect_err("cost");
    assert!(poor.contains("Insufficient Light"), "{poor}");
    broke["values"] = json!({"[\"pc\", \"light\"]": 1});
    // The gate passes. The session still has to contain the procedure the command runs.
    let played = submit(
        &session(json!({
            "document": {
                "procedures": [{
                    "id": "search",
                    "player_action": true,
                    "steps": [{"op": "set", "name": "note", "type": "boolean", "value": {"lit": true}}]
                }]
            }
        })),
        &json!({"type": "play", "procedure": "search", "actor": "pc", "inputs": {}, "view": broke}).to_string(),
    )
    .expect("legal");
    let body: serde_json::Value = serde_json::from_str(&played).unwrap();
    assert_eq!(body["status"], "completed");
}

#[test]
fn an_unbound_numeric_input_is_refused_before_the_procedure_spends() {
    let view = json!({
        "actor": "pc",
        "kind": "pc",
        "present": true,
        "alive": true,
        "ended": false,
        "procedures": [{
            "id": "mark",
            "label": "Mark",
            "player_action": true,
            "inputs": [{"name": "stake", "type": "number"}],
            "cost": [{"resource": "light", "amount": 1}],
            "steps": [{"op": "set", "name": "note", "type": "boolean", "value": {"lit": true}}]
        }],
        "resources": {"light": {"id": "light", "label": "Light", "min": 0, "max": 2}},
        "values": {"[\"pc\", \"light\"]": 1},
        "tracks": {},
        "zones": {},
        "profile": {},
        "known_facts": [],
        "scenario_facts": [],
        "done_procs": []
    });
    let offered = enedi_core::offers::offers(&view.to_string()).expect("offers");
    let offered: serde_json::Value = serde_json::from_str(&offered).unwrap();
    let blocked = offered["actions"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["id"] == "mark"))
        .and_then(|row| row["blocked"].as_str())
        .unwrap_or("");
    assert_eq!(blocked, "Bind the input stake in Studio");
    let refused = submit(
        &session(json!({
            "document": {
                "procedures": [{
                    "id": "mark",
                    "label": "Mark",
                    "player_action": true,
                    "inputs": [{"name": "stake", "type": "number"}],
                    "cost": [{"resource": "light", "amount": 1}],
                    "steps": [{"op": "set", "name": "note", "type": "boolean", "value": {"lit": true}}]
                }],
                "resources": [{
                    "id": "light", "label": "Light", "initial": 1, "max": 2, "owner": "personal"
                }]
            },
            "values": {"[\"pc\", \"light\"]": 1}
        })),
        &json!({
            "type": "play",
            "procedure": "mark",
            "actor": "pc",
            "inputs": {"actor": "pc"},
            "view": view
        })
        .to_string(),
    )
    .expect_err("unbound");
    assert!(
        refused.contains("Bind the input stake in Studio"),
        "{refused}"
    );
}

#[test]
fn replay_follows_search_then_the_window_then_brace_and_a_changed_event_diverges() {
    let opening = session(json!({
        "document": {
            "procedures": [
                {"id": "steady", "steps": [{"op": "emit", "event": "steady"}]},
                {"id": "brace", "steps": [{"op": "emit", "event": "braced"}]},
                {"id": "search", "steps": [
                    {"op": "wait", "kind": "before", "procedure": "steady", "optional": true},
                    {"op": "wait", "kind": "reaction", "procedure": "brace", "optional": true},
                    {"op": "emit", "event": "found"}
                ]}
            ]
        }
    }));
    let search = played(
        &opening,
        r#"{"id":"search-1","type":"play","procedure":"search","actor":"ada","inputs":{}}"#,
    );
    assert_eq!(search["status"], "waiting_reaction");
    let mut window_session = search["session"].clone();
    window_session["command_log"] = search["command_log"].clone();
    let window = played(
        &window_session.to_string(),
        r#"{"id":"window-1","type":"answer","actor":"ada","choice":{"option":"play","actor":"ada"}}"#,
    );
    assert_eq!(window["status"], "waiting_reaction");
    assert_eq!(window["waiting"]["procedure"], "brace");
    let mut brace_session = window["session"].clone();
    brace_session["command_log"] = window["command_log"].clone();
    let brace = played(
        &brace_session.to_string(),
        r#"{"id":"brace-1","type":"answer","actor":"ada","choice":{"reaction":"brace","actor":"ada"}}"#,
    );
    assert_eq!(brace["status"], "completed");
    let log = &brace["command_log"];
    let close: serde_json::Value =
        serde_json::from_str(&replay_logged(&opening, &log.to_string()).expect("replay")).unwrap();
    assert_eq!(close["ok"], json!(true), "{close}");
    assert_eq!(close["divergences"], json!([]));
    assert_eq!(log["search-1"]["seq"], 1);
    assert_eq!(log["window-1"]["seq"], 2);
    assert_eq!(log["brace-1"]["seq"], 3);

    let mut reversed = serde_json::Map::new();
    for key in ["brace-1", "search-1", "window-1"] {
        reversed.insert(key.to_string(), log[key].clone());
    }
    let reordered: serde_json::Value = serde_json::from_str(
        &replay_logged(&opening, &serde_json::Value::Object(reversed).to_string()).expect("order"),
    )
    .unwrap();
    assert_eq!(reordered["ok"], json!(true), "{reordered}");

    let mut tampered = log.clone();
    tampered["brace-1"]["events"]
        .as_array_mut()
        .expect("events")
        .push(json!({"id": "invented"}));
    let caught: serde_json::Value = serde_json::from_str(
        &replay_logged(&opening, &tampered.to_string()).expect("tampered replay"),
    )
    .unwrap();
    assert_eq!(caught["ok"], json!(false), "{caught}");
    assert!(
        caught["divergences"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == "brace-1" && row["note"] == "events diverged"),
        "{caught}"
    );
}

fn played(session: &str, command: &str) -> serde_json::Value {
    serde_json::from_str(&submit(session, command).expect("command")).expect("json")
}

#[test]
fn replay_rejects_a_changed_digest_command_or_id_and_a_digest_only_row() {
    let (opening, log) = search_window_brace();
    let mut digest = log.clone();
    digest["search-1"]["digest"] = json!("not-the-digest");
    let caught = replayed(&opening, &digest);
    assert_eq!(caught["ok"], json!(false), "{caught}");
    assert!(diverged(&caught, "search-1", "digest diverged"), "{caught}");

    let mut command = log.clone();
    command["window-1"]["command"] = json!("play");
    let caught = replayed(&opening, &command);
    assert!(
        diverged(&caught, "window-1", "command diverged"),
        "{caught}"
    );

    let mut renamed = serde_json::Map::new();
    for (key, value) in log.as_object().expect("log") {
        let key = if key == "brace-1" {
            "brace-renamed"
        } else {
            key.as_str()
        };
        renamed.insert(key.to_string(), value.clone());
    }
    let caught = replayed(&opening, &serde_json::Value::Object(renamed));
    assert!(
        diverged(&caught, "brace-renamed", "id diverged"),
        "{caught}"
    );

    let digest_only = json!({"search-1": {"digest": "abc"}});
    let caught = replayed(&opening, &digest_only);
    assert_eq!(caught["ok"], json!(false), "{caught}");
    assert!(
        diverged(&caught, "search-1", "request diverged"),
        "{caught}"
    );
    assert!(
        diverged(&caught, "search-1", "sequence diverged"),
        "{caught}"
    );
}

fn search_window_brace() -> (String, serde_json::Value) {
    let opening = session(json!({
        "document": {
            "procedures": [
                {"id": "steady", "steps": [{"op": "emit", "event": "steady"}]},
                {"id": "brace", "steps": [{"op": "emit", "event": "braced"}]},
                {"id": "search", "steps": [
                    {"op": "wait", "kind": "before", "procedure": "steady", "optional": true},
                    {"op": "wait", "kind": "reaction", "procedure": "brace", "optional": true},
                    {"op": "emit", "event": "found"}
                ]}
            ]
        }
    }));
    let search = played(
        &opening,
        r#"{"id":"search-1","type":"play","procedure":"search","actor":"ada","inputs":{}}"#,
    );
    let mut window_session = search["session"].clone();
    window_session["command_log"] = search["command_log"].clone();
    let window = played(
        &window_session.to_string(),
        r#"{"id":"window-1","type":"answer","actor":"ada","choice":{"option":"play","actor":"ada"}}"#,
    );
    let mut brace_session = window["session"].clone();
    brace_session["command_log"] = window["command_log"].clone();
    let brace = played(
        &brace_session.to_string(),
        r#"{"id":"brace-1","type":"answer","actor":"ada","choice":{"reaction":"brace","actor":"ada"}}"#,
    );
    (opening, brace["command_log"].clone())
}

fn replayed(session: &str, log: &serde_json::Value) -> serde_json::Value {
    serde_json::from_str(&replay_logged(session, &log.to_string()).expect("replay")).expect("json")
}

fn diverged(body: &serde_json::Value, id: &str, note: &str) -> bool {
    body["divergences"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["id"] == id && row["note"] == note)
}

#[test]
fn replay_sequence_requires_consecutive_positive_integers() {
    let (opening, log) = search_window_brace();
    for (id, seq) in [
        ("brace-1", json!(99)),
        ("search-1", json!(-1)),
        ("search-1", json!(0)),
        ("search-1", json!(true)),
        ("window-1", json!(2.5)),
        ("brace-1", json!("3")),
    ] {
        let mut changed = log.clone();
        changed[id]["seq"] = seq.clone();
        let result = replayed(&opening, &changed);
        assert_eq!(result["ok"], false, "{id} seq={seq}: {result}");
        assert!(
            diverged(&result, id, "sequence diverged"),
            "{id} seq={seq}: {result}"
        );
    }
    let mut duplicate = log;
    duplicate["brace-1"]["seq"] = json!(2);
    assert_eq!(replayed(&opening, &duplicate)["ok"], false);
}

#[test]
fn replay_sequence_detects_a_missing_refusal_even_when_state_is_unchanged() {
    let opening = session(json!({
        "document": {"procedures": [{
            "id": "sealed", "available": {"lit": false}, "steps": []
        }]}
    }));
    let mut current: serde_json::Value = serde_json::from_str(&opening).unwrap();
    for id in ["one", "two", "three"] {
        let command = json!({
            "id": id, "type": "play", "procedure": "sealed", "actor": "ada", "inputs": {}
        });
        let result = played(&current.to_string(), &command.to_string());
        assert_eq!(result["status"], "refused", "{result}");
        current = result["session"].clone();
        current["command_log"] = result["command_log"].clone();
    }
    let log = &mut current["command_log"];
    assert_eq!(replayed(&opening, log)["ok"], true);
    log.as_object_mut().unwrap().remove("two").unwrap();
    let result = replayed(&opening, log);
    assert_eq!(result["ok"], false, "{result}");
    assert!(diverged(&result, "three", "sequence diverged"), "{result}");
}
fn finish_like_host(session: &str, command: &str) -> serde_json::Value {
    let applied = submit(session, command).expect("apply");
    let finished = finish(&applied, command).expect("complete");
    serde_json::from_str(&finished).unwrap()
}

#[test]
fn complete_command_keeps_earlier_ids_and_a_retry_of_the_first_is_a_duplicate() {
    let started = session(json!({
        "document": {
            "procedures": [{
                "id": "gain",
                "player_action": true,
                "steps": [{
                    "op": "set",
                    "name": "note",
                    "type": "boolean",
                    "value": {"lit": true}
                }]
            }]
        }
    }));
    let first_command = r#"{"schema":1,"id":"alpha-gain-1","type":"play","procedure":"gain","actor":"pc","inputs":{}}"#;
    let first = finish_like_host(&started, first_command);
    assert_eq!(first["status"], "completed", "{first}");
    assert!(first["command_log"]["alpha-gain-1"].is_object(), "{first}");

    let mut second_session: serde_json::Value = first["session"].clone();
    second_session["command_log"] = first["command_log"].clone();
    let second_command = r#"{"schema":1,"id":"beta-gain-1","type":"play","procedure":"gain","actor":"pc","inputs":{}}"#;
    let second = finish_like_host(&second_session.to_string(), second_command);
    assert_eq!(second["status"], "completed", "{second}");
    assert!(
        second["command_log"]["alpha-gain-1"].is_object(),
        "later complete_command dropped the earlier id: {second}"
    );
    assert!(second["command_log"]["beta-gain-1"].is_object(), "{second}");

    let mut retry_session: serde_json::Value = second["session"].clone();
    retry_session["command_log"] = second["command_log"].clone();
    let retry: serde_json::Value =
        serde_json::from_str(&submit(&retry_session.to_string(), first_command).expect("retry"))
            .unwrap();
    assert_eq!(retry["duplicate"], true, "{retry}");
    assert_eq!(retry["command_log"]["alpha-gain-1"]["seq"], 1);
    assert_eq!(retry["command_log"]["beta-gain-1"]["seq"], 2);

    let conflict = submit(
        &retry_session.to_string(),
        r#"{"schema":1,"id":"alpha-gain-1","type":"play","procedure":"gain","actor":"pc","inputs":{"note":"other"}}"#,
    )
    .expect_err("conflict");
    assert!(conflict.contains("payload conflict"), "{conflict}");
}
