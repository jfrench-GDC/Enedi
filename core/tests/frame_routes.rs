use enedi_core::frame;
use serde_json::{json, Value};

fn program() -> Value {
    json!({
        "version": 1,
        "roles": ["composer", "critic", "scout"],
        "default_role": "composer",
        "challenge_delay": 1,
        "tick_cost": 1,
        "peek_drift": 2,
        "text_limit": 500,
        "scenario_drift": true,
        "ordered_batch": false,
        "min_seals": "all",
        "max_open_challenges": null,
        "ticks_lte": 0,
        "drift_gte": 3,
        "moves": [
            {"id": "cite", "op": "add_cites", "cost": 0, "discounts": {}},
            {"id": "challenge", "op": "open_challenge", "cost": 1, "discounts": {"critic": 1}, "used_field": "quorum_free_challenge"},
            {"id": "revise", "op": "amend_warrant", "cost": 0, "discounts": {}},
            {"id": "propose", "op": "insert_warrant", "cost": 1, "discounts": {"composer": 1}, "used_field": "quorum_free_propose_used"},
            {"id": "retrieve", "op": "reveal_fact", "cost": 1, "discounts": {}},
            {"id": "seal", "op": "seal_frame", "cost": 0, "discounts": {}},
            {"id": "pass", "op": "wait", "cost": 0, "discounts": {}}
        ]
    })
}

fn snapshot(frame: Value) -> Value {
    json!({
        "program": program(),
        "state": {
            "ticks": 4, "max_drift": 3, "opacity": 4, "drift": 0,
            "frame": frame, "ledger": [{"id":"seed","text":"Carrier"}],
            "cache": [], "seals": {}, "challenges": [], "acted_this_pulse": [],
            "pulse": 1, "locked": false, "failed": false, "fail_reason": ""
        },
        "party": {
            "ada": {"name":"Ada","sheet":{"role":"composer","attention":5}},
            "bo": {"name":"Bo","sheet":{"role":"scout","attention":5}}
        }
    })
}

#[test]
fn frame_digest_matches_the_python_ascii_oracle() {
    for (frame, digest) in [
        (json!([]), "4f53cda18c2b"),
        (
            json!([{"id":"w1","text":"Handshake","cites":["b","a"],"gap":false}]),
            "a64e72eee236",
        ),
        (
            json!([{"id":"w1","text":"Café — 信号","cites":["seed"],"gap":false}]),
            "4cd0b87e0d88",
        ),
        (
            json!([{"id":"w1","text":"tab\there","cites":[],"gap":true}]),
            "4376cdd587f2",
        ),
    ] {
        let report: Value = serde_json::from_str(
            &frame::project(&json!({"type":"digest","frame":frame}).to_string()).unwrap(),
        )
        .unwrap();
        assert_eq!(report["digest"], digest);
    }
}

#[test]
fn renamed_moves_keep_the_same_frame_and_refuse_an_empty_seal() {
    let mut plan = program();
    plan["moves"][3]["id"] = json!("lodge");
    plan["moves"][5]["id"] = json!("bind");
    let mut table = snapshot(json!([]));
    table["program"] = plan;
    let refused = frame::project(
        &json!({"type":"inspect","actor":"ada","program":table["program"],"state":table["state"],"party":table["party"]})
            .to_string(),
    )
    .unwrap();
    let view: Value = serde_json::from_str(&refused).unwrap();
    let seal = view["offers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "bind")
        .unwrap();
    assert_eq!(seal["blocked"], true);

    let session = table.to_string();
    let proposed: Value = serde_json::from_str(
        &enedi_core::executor::apply_command(
            &session,
            &json!({"schema":1,"type":"frame_move","actor":"ada","move":"lodge",
                    "inputs":{"text":"Carrier holds","cites":["seed"]}})
            .to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(proposed["result"]["move"], "lodge");
    assert_eq!(proposed["result"]["op"], "insert_warrant");
    assert_eq!(proposed["result"]["actor"], "ada");
    assert_eq!(proposed["result"]["actor_name"], "Ada");
    assert_eq!(proposed["state"]["frame"][0]["cites"], json!(["seed"]));
    assert_eq!(proposed["sheets"]["ada"]["quorum_free_propose_used"], true);
}

#[test]
fn a_refused_frame_move_does_not_return_a_partial_write() {
    let table = snapshot(json!([]));
    let err = enedi_core::executor::apply_command(
        &table.to_string(),
        &json!({"schema":1,"type":"frame_move","actor":"ada","move":"seal","inputs":{}})
            .to_string(),
    )
    .unwrap_err();
    assert!(err.contains("empty Frame"));
}
