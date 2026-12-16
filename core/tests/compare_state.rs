use enedi_core::replay::{compare_state, fingerprint, replay_close};

#[test]
fn key_order_does_not_change_the_campaign() {
    let left = r#"{"hp":10,"offers":[{"id":"search","blocked":""}]}"#;
    let right = r#"{"offers":[{"blocked":"","id":"search"}],"hp":10}"#;
    let body: serde_json::Value =
        serde_json::from_str(&compare_state(left, right).unwrap()).unwrap();
    assert_eq!(body["same"], true);
}

#[test]
fn a_replay_drops_the_decision_ticket_before_it_compares() {
    let snapshot = r#"{
        "state": {"pending": {"decision": "decision_abc", "actor": "pc", "name": "search",
            "session": {"pause": {"kind": "choice", "options": [{"id": "yes"}]}}}},
        "offers": {"pc": {"waiting": "", "actions": [
            {"id": "answer-decision_abc-0", "blocked": ""},
            {"id": "search", "blocked": ""}
        ]}},
        "entities": [{"id": "pc", "kind": "pc", "name": "Charles", "data": {"hp": 10}}],
        "facts": [{"id": "map", "known_by": ["pc"]}]
    }"#;
    let body: serde_json::Value = serde_json::from_str(&fingerprint(snapshot).unwrap()).unwrap();
    assert_eq!(body["offers"]["pc"]["actions"][0]["id"], "answer-0");
    assert!(body["pending"].get("decision").is_none());
    assert_eq!(body["entities"]["pc"]["data"]["hp"], 10);
    let changed = body.clone();
    let mut other = changed;
    other["entities"]["pc"]["data"]["hp"] = serde_json::json!(0);
    let verdict: serde_json::Value = serde_json::from_str(
        &replay_close(
            &serde_json::json!({
                "divergences": [],
                "final_location": "hall",
                "expected_location": "hall",
                "status": "playing",
                "seated": true,
                "actual": body,
                "recorded": other,
            })
            .to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(verdict["ok"], false);
    assert_eq!(verdict["divergences"][0]["note"], "seated state diverged");
}

#[test]
fn a_changed_hit_point_total_is_a_different_campaign() {
    let left = r#"{"entities":{"pc":{"hp":10}}}"#;
    let right = r#"{"entities":{"pc":{"hp":0}}}"#;
    let body: serde_json::Value =
        serde_json::from_str(&compare_state(left, right).unwrap()).unwrap();
    assert_eq!(body["same"], false);
}
