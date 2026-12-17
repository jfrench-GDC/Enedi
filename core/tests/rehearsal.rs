use enedi_core::rehearsal::rehearse;
use serde_json::{json, Value};

fn harbour(position: usize) -> Value {
    let rules = serde_json::from_str(include_str!("harbour.json")).unwrap();
    let mut case: Value = serde_json::from_str(include_str!("harbour-case.json")).unwrap();
    case["commands"][0]["positions"][0] = json!(position);
    rehearse(&rules, serde_json::from_value(case).unwrap()).unwrap()["receipts"][0].clone()
}

#[test]
fn positions_read_authored_faces_and_blank_is_distinct_from_zero() {
    for (i, face) in [
        json!({"symbol":"Glow"}),
        json!("blank"),
        json!({"number":0}),
    ]
    .iter()
    .enumerate()
    {
        let receipt = harbour(i + 1);
        assert_eq!(receipt["accepted"], true);
        let roll = receipt["trace"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["die"] == "ada.die.signal")
            .unwrap();
        assert_eq!(&roll["face"], face);
    }
}

fn reaction_document() -> enedi_core::model::Ruleset {
    serde_json::from_str(include_str!("reaction_scenario.json")).unwrap()
}

fn rehearse_case(commands: Value) -> Value {
    let case = serde_json::from_value(json!({"seed": 1, "commands": commands})).unwrap();
    rehearse(&reaction_document(), case).unwrap()
}

fn balances(receipt: &Value) -> &Value {
    &receipt["state"]["balances"]
}

#[test]
fn reaction_window_pauses_for_play_or_pass_and_a_refusal_keeps_state() {
    let play = json!([
        {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.sealed"},
        {"kind": "play", "seat": "bo.seat.player", "action": "ada.action.search", "positions": [4, 4]},
        {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.search", "positions": [4, 4]},
        {"kind": "answer", "seat": "bo.seat.player", "ticket": 3, "option": "play"},
        {"kind": "answer", "seat": "ada.seat.player", "ticket": 3, "option": "later"},
        {"kind": "answer", "seat": "ada.seat.player", "ticket": 3, "option": "play"},
        {"kind": "end_turn"}
    ]);
    let receipts = rehearse_case(play)["receipts"].clone();
    let opening = balances(&receipts[0]).clone();
    assert_eq!(receipts[0]["reason"], "Requirement not met");
    assert_eq!(receipts[0]["accepted"], false);
    assert_eq!(opening["ada.resource.oil"], 2);
    assert_eq!(opening["bo.resource.oil"], 2);
    assert_eq!(opening["table.resource.mark"], 7);
    assert_eq!(opening["ada.track.light"], 1);
    assert_eq!(opening["ada.track.tide"], 0);
    assert_eq!(receipts[0]["state"]["conditions"], json!({}));

    assert_eq!(receipts[1]["reason"], "Wrong seat");
    assert_eq!(balances(&receipts[1]), &opening);

    let pending = &receipts[2]["pending"];
    assert_eq!(receipts[2]["accepted"], true);
    assert_eq!(pending["prompt"], "Play a reaction or pass.");
    assert_eq!(pending["window"], "reaction");
    assert_eq!(pending["ability"], "lamp.template.brass.ability.brace");
    assert_eq!(
        pending["options"],
        json!([{"id": "play", "label": "Play"}, {"id": "pass", "label": "Pass"}])
    );
    assert_eq!(balances(&receipts[2]), &opening);
    assert_eq!(receipts[2]["outputs"], json!({}));

    assert_eq!(receipts[3]["reason"], "Wrong seat");
    assert_eq!(receipts[3]["pending"], receipts[2]["pending"]);
    assert_eq!(balances(&receipts[3]), &opening);
    assert_eq!(receipts[4]["reason"], "Unknown option");
    assert_eq!(receipts[4]["pending"]["ticket"], 3);
    assert_eq!(balances(&receipts[4]), &opening);

    let done = &receipts[5];
    assert_eq!(done["accepted"], true);
    assert_eq!(done["outputs"]["found"], false);
    assert_eq!(done["captures"]["inner"]["readings"]["margin"], 0);
    assert_eq!(done["captures"]["outer"]["readings"]["margin"], -1);
    assert_ne!(
        done["captures"]["inner"]["readings"]["margin"],
        done["captures"]["outer"]["readings"]["margin"]
    );
    assert_eq!(balances(done)["ada.resource.oil"], 1);
    assert_eq!(balances(done)["bo.resource.oil"], 2);
    assert_eq!(balances(done)["table.resource.mark"], 7);
    assert_eq!(balances(done)["ada.track.light"], 2);
    assert_eq!(balances(done)["ada.track.tide"], 1);
    assert_eq!(done["state"]["conditions"]["ada.condition.wet"], 1);

    let expired = &receipts[6];
    assert_eq!(expired["accepted"], true);
    assert_eq!(expired["state"]["conditions"], json!({}));
    assert_eq!(balances(expired)["ada.resource.oil"], 1);
    assert_eq!(balances(expired)["ada.track.tide"], 1);
    assert_eq!(balances(expired)["table.resource.mark"], 7);
    assert_eq!(balances(expired)["bo.resource.oil"], 2);
    assert!(expired["trace"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row.get("expired").and_then(Value::as_str) == Some("ada.condition.wet")));

    let again = rehearse_case(json!([
        {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.sealed"},
        {"kind": "play", "seat": "bo.seat.player", "action": "ada.action.search", "positions": [4, 4]},
        {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.search", "positions": [4, 4]},
        {"kind": "answer", "seat": "bo.seat.player", "ticket": 3, "option": "play"},
        {"kind": "answer", "seat": "ada.seat.player", "ticket": 3, "option": "later"},
        {"kind": "answer", "seat": "ada.seat.player", "ticket": 3, "option": "play"},
        {"kind": "end_turn"}
    ]));
    assert_eq!(again["receipts"], receipts);

    let passed = rehearse_case(json!([
        {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.search", "positions": [4, 4]},
        {"kind": "answer", "seat": "ada.seat.player", "ticket": 1, "option": "pass"},
        {"kind": "end_turn"}
    ]))["receipts"]
        .clone();
    assert_eq!(passed[1]["outputs"]["found"], false);
    assert_eq!(passed[1]["captures"]["inner"]["readings"]["margin"], 0);
    assert_eq!(balances(&passed[1])["ada.resource.oil"], 2);
    assert_eq!(balances(&passed[1])["ada.track.light"], 1);
    assert_eq!(balances(&passed[1])["ada.track.tide"], 1);
    assert_eq!(passed[1]["state"]["conditions"]["ada.condition.wet"], 1);
    assert_eq!(passed[2]["state"]["conditions"], json!({}));
    assert_eq!(balances(&passed[2])["ada.resource.oil"], 2);
    assert_eq!(balances(&passed[2])["bo.resource.oil"], 2);
}

#[test]
fn a_reaction_that_cannot_be_paid_leaves_the_parent_result() {
    let mut doc = serde_json::from_str::<Value>(include_str!("reaction_scenario.json")).unwrap();
    doc["rules"]["resources"][0]["initial"] = json!(0);
    let rules: enedi_core::model::Ruleset = serde_json::from_value(doc).unwrap();
    let case = serde_json::from_value(json!({
        "seed": 1,
        "commands": [
            {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.search", "positions": [4, 4]},
            {"kind": "answer", "seat": "ada.seat.player", "ticket": 1, "option": "play"},
            {"kind": "end_turn"}
        ]
    }))
    .unwrap();
    let receipts = rehearse(&rules, case).unwrap()["receipts"].clone();
    assert_eq!(receipts[0]["pending"]["options"][0]["id"], "play");
    assert_eq!(balances(&receipts[0])["ada.resource.oil"], 0);
    let done = &receipts[1];
    assert_eq!(done["accepted"], true);
    assert_eq!(done["outputs"]["found"], false);
    assert_eq!(done["captures"]["inner"]["readings"]["margin"], 0);
    assert_eq!(balances(done)["ada.resource.oil"], 0);
    assert_eq!(balances(done)["ada.track.light"], 1);
    assert_eq!(balances(done)["ada.track.tide"], 1);
    assert_eq!(balances(done)["table.resource.mark"], 7);
    assert_eq!(balances(done)["bo.resource.oil"], 2);
    assert_eq!(done["state"]["conditions"]["ada.condition.wet"], 1);
    assert_eq!(receipts[2]["state"]["conditions"], json!({}));
    assert_eq!(balances(&receipts[2])["ada.resource.oil"], 0);
}

fn timing_rules(window: &str, oil: i64) -> enedi_core::model::Ruleset {
    let mut doc = serde_json::from_str::<Value>(include_str!("reaction_scenario.json")).unwrap();
    doc["rules"]["templates"][0]["abilities"][0]["window"] = json!(window);
    doc["rules"]["procedures"][1]["steps"][2]["window"] = json!(window);
    doc["rules"]["resources"][0]["initial"] = json!(oil);
    serde_json::from_value(doc).unwrap()
}

fn timing_receipts(window: &str, oil: i64, commands: Value) -> Value {
    let case = serde_json::from_value(json!({"seed": 1, "commands": commands})).unwrap();
    rehearse(&timing_rules(window, oil), case).unwrap()["receipts"].clone()
}

#[test]
fn timing_windows_pause_for_play_or_pass_and_a_refusal_keeps_state() {
    for window in ["before", "after"] {
        let prompt = match window {
            "before" => "Play before this step or pass.",
            "after" => "Play after this step or pass.",
            _ => unreachable!(),
        };
        let play = json!([
            {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.search", "positions": [4, 4]},
            {"kind": "answer", "seat": "bo.seat.player", "ticket": 1, "option": "play"},
            {"kind": "cancel", "seat": "bo.seat.player", "ticket": 1},
            {"kind": "answer", "seat": "ada.seat.player", "ticket": 9, "option": "play"},
            {"kind": "end_turn"},
            {"kind": "answer", "seat": "ada.seat.player", "ticket": 1, "option": "later"},
            {"kind": "answer", "seat": "ada.seat.player", "ticket": 1, "option": "play"},
            {"kind": "end_turn"}
        ]);
        let receipts = timing_receipts(window, 2, play.clone());
        let opening = balances(&receipts[0]).clone();
        let pending = &receipts[0]["pending"];
        assert_eq!(receipts[0]["accepted"], true);
        assert_eq!(pending["prompt"], prompt);
        assert_eq!(pending["window"], window);
        assert_eq!(pending["ability"], "lamp.template.brass.ability.brace");
        assert_eq!(
            pending["options"],
            json!([{"id": "play", "label": "Play"}, {"id": "pass", "label": "Pass"}])
        );
        assert_eq!(opening["ada.resource.oil"], 2);
        assert_eq!(opening["bo.resource.oil"], 2);
        assert_eq!(opening["table.resource.mark"], 7);
        assert_eq!(opening["ada.track.light"], 1);
        assert_eq!(opening["ada.track.tide"], 0);
        assert_eq!(receipts[0]["state"]["conditions"], json!({}));
        assert_eq!(receipts[0]["outputs"], json!({}));

        assert_eq!(receipts[1]["reason"], "Wrong seat");
        assert_eq!(receipts[2]["reason"], "Wrong seat");
        assert_eq!(receipts[3]["reason"], "Stale choice");
        assert_eq!(receipts[4]["reason"], "Choice pending");
        assert_eq!(receipts[5]["reason"], "Unknown option");
        for refused in receipts.as_array().unwrap()[1..=5].iter() {
            assert_eq!(refused["accepted"], false);
            assert_eq!(refused["pending"], receipts[0]["pending"]);
            assert_eq!(balances(refused), &opening);
            assert_eq!(refused["outputs"], json!({}));
            assert_eq!(refused["state"]["conditions"], json!({}));
        }

        let done = &receipts[6];
        assert_eq!(done["accepted"], true);
        assert_eq!(done["outputs"]["found"], false);
        assert_eq!(done["captures"]["inner"]["readings"]["margin"], 0);
        assert_eq!(done["captures"]["outer"]["readings"]["margin"], -1);
        assert_ne!(
            done["captures"]["inner"]["readings"]["margin"],
            done["captures"]["outer"]["readings"]["margin"]
        );
        assert_eq!(balances(done)["ada.resource.oil"], 1);
        assert_eq!(balances(done)["bo.resource.oil"], 2);
        assert_eq!(balances(done)["table.resource.mark"], 7);
        assert_eq!(balances(done)["ada.track.light"], 2);
        assert_eq!(balances(done)["ada.track.tide"], 1);
        assert_eq!(done["state"]["conditions"]["ada.condition.wet"], 1);
        let trace = done["trace"].as_array().unwrap();
        assert!(trace.iter().any(|row| {
            row.get("window").and_then(Value::as_str) == Some(window)
                && row.get("ability").and_then(Value::as_str)
                    == Some("lamp.template.brass.ability.brace")
        }));
        assert!(trace.iter().any(|row| {
            row.get("account").and_then(Value::as_str) == Some("ada.resource.oil")
                && row.get("before") == Some(&json!(2))
                && row.get("after") == Some(&json!(1))
        }));

        let expired = &receipts[7];
        assert_eq!(expired["accepted"], true);
        assert_eq!(expired["state"]["conditions"], json!({}));
        assert_eq!(balances(expired)["ada.resource.oil"], 1);
        assert_eq!(balances(expired)["ada.track.light"], 2);
        assert_eq!(balances(expired)["ada.track.tide"], 1);
        assert_eq!(balances(expired)["table.resource.mark"], 7);
        assert_eq!(balances(expired)["bo.resource.oil"], 2);

        let again = timing_receipts(window, 2, play);
        assert_eq!(again, receipts);

        let passed = timing_receipts(
            window,
            2,
            json!([
                {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.search", "positions": [4, 4]},
                {"kind": "answer", "seat": "ada.seat.player", "ticket": 1, "option": "pass"},
                {"kind": "end_turn"}
            ]),
        );
        assert_eq!(passed[1]["outputs"]["found"], false);
        assert_eq!(passed[1]["captures"]["inner"]["readings"]["margin"], 0);
        assert_eq!(passed[1]["captures"]["outer"]["readings"]["margin"], -1);
        assert_eq!(balances(&passed[1])["ada.resource.oil"], 2);
        assert_eq!(balances(&passed[1])["ada.track.light"], 1);
        assert_eq!(balances(&passed[1])["ada.track.tide"], 1);
        assert_eq!(balances(&passed[1])["bo.resource.oil"], 2);
        assert_eq!(balances(&passed[1])["table.resource.mark"], 7);
        assert_eq!(passed[1]["state"]["conditions"]["ada.condition.wet"], 1);
        assert!(passed[1]["trace"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| { row.get("account").and_then(Value::as_str) != Some("ada.resource.oil") }));
        assert_eq!(passed[2]["state"]["conditions"], json!({}));
        assert_eq!(balances(&passed[2])["ada.resource.oil"], 2);

        let unpaid = timing_receipts(
            window,
            0,
            json!([
                {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.search", "positions": [4, 4]},
                {"kind": "answer", "seat": "ada.seat.player", "ticket": 1, "option": "play"},
                {"kind": "end_turn"}
            ]),
        );
        assert_eq!(unpaid[0]["pending"]["window"], window);
        assert_eq!(balances(&unpaid[0])["ada.resource.oil"], 0);
        let skipped = &unpaid[1];
        assert_eq!(skipped["accepted"], true);
        assert_eq!(skipped["outputs"]["found"], false);
        assert_eq!(skipped["captures"]["inner"]["readings"]["margin"], 0);
        assert_eq!(balances(skipped)["ada.resource.oil"], 0);
        assert_eq!(balances(skipped)["ada.track.light"], 1);
        assert_eq!(balances(skipped)["ada.track.tide"], 1);
        assert_eq!(balances(skipped)["table.resource.mark"], 7);
        assert_eq!(balances(skipped)["bo.resource.oil"], 2);
        assert_eq!(skipped["state"]["conditions"]["ada.condition.wet"], 1);
        assert!(skipped["trace"].as_array().unwrap().iter().any(|row| {
            row.get("timing").and_then(Value::as_str)
                == Some("Balance outside bounds: ada.resource.oil")
                && row.get("window").and_then(Value::as_str) == Some(window)
        }));
        assert_eq!(unpaid[2]["state"]["conditions"], json!({}));
        assert_eq!(balances(&unpaid[2])["ada.resource.oil"], 0);

        let cancelled = timing_receipts(
            window,
            2,
            json!([
                {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.search", "positions": [4, 4]},
                {"kind": "cancel", "seat": "ada.seat.player", "ticket": 1}
            ]),
        );
        assert_eq!(cancelled[1]["accepted"], false);
        assert_eq!(cancelled[1]["reason"], "Cancelled");
        assert_eq!(cancelled[1].get("pending"), None);
        assert_eq!(balances(&cancelled[1])["ada.resource.oil"], 2);
        assert_eq!(balances(&cancelled[1])["ada.track.light"], 1);
        assert_eq!(balances(&cancelled[1])["ada.track.tide"], 0);
        assert_eq!(balances(&cancelled[1])["table.resource.mark"], 7);
        assert_eq!(balances(&cancelled[1])["bo.resource.oil"], 2);
        assert_eq!(cancelled[1]["state"]["conditions"], json!({}));
        assert_eq!(cancelled[1]["outputs"], json!({}));
    }
}

#[test]
fn an_action_window_pays_immediately_and_does_not_pause() {
    let receipts = timing_receipts(
        "action",
        2,
        json!([
            {"kind": "play", "seat": "ada.seat.player", "action": "ada.action.search", "positions": [4, 4]},
            {"kind": "end_turn"}
        ]),
    );
    let done = &receipts[0];
    assert_eq!(done["accepted"], true);
    assert_eq!(done.get("pending"), None);
    assert_eq!(done["outputs"]["found"], false);
    assert_eq!(done["captures"]["inner"]["readings"]["margin"], 0);
    assert_eq!(done["captures"]["outer"]["readings"]["margin"], -1);
    assert_eq!(balances(done)["ada.resource.oil"], 1);
    assert_eq!(balances(done)["ada.track.light"], 2);
    assert_eq!(balances(done)["ada.track.tide"], 1);
    assert_eq!(balances(done)["table.resource.mark"], 7);
    assert_eq!(balances(done)["bo.resource.oil"], 2);
    assert_eq!(done["state"]["conditions"]["ada.condition.wet"], 1);
    assert_eq!(receipts[1]["state"]["conditions"], json!({}));
    assert_eq!(balances(&receipts[1])["ada.resource.oil"], 1);
}

#[test]
fn invalid_forced_draws_leave_the_character_at_the_pier() {
    for pos in [0, 4] {
        let r = harbour(pos);
        assert_eq!(r["reason"], "Invalid face position");
        assert_eq!(r["state"]["locations"]["ada"], "port.place.pier");
        assert_eq!(r["state"]["balances"]["ada.resource.oil"], 3);
        assert_eq!(r["outputs"], json!({}));
    }
}
