//! Requirement 05. The four ways a rule may run, at a table.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

// What each way asks for before the rule runs, and who answers.
fn asks() -> Value {
    json!({
        "manual": ["waiting_choice", "This action waits for you before it runs.", null],
        "assisted": ["waiting_choice", "Confirm this action before it runs.", null],
        "adjudicated": ["waiting_participant", "Approve this action before it runs.", "gm"]
    })
}

fn waiting_book(level: &str) -> Value {
    let mut body = construct(
        "wait",
        "Wait",
        json!([
            {"op": "adjust", "resource": "mark", "amount": {"lit": 1}},
            {"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}
        ]),
        json!({"outputs": [{"name": "n", "type": "number"}]}),
    );
    body["player_action"] = json!(true);
    if !level.is_empty() {
        body["automation_level"] = json!(level);
    }
    document(
        json!([body]),
        json!({
            "revision": "auto",
            "resources": [
                {
                    "id": "mark",
                    "label": "Mark",
                    "min": 0,
                    "max": 9,
                    "initial": 0,
                    "owner": "personal"
                }
            ]
        }),
    )
}

/// 05. Automated, Assisted, Manual, and Adjudicated each run on the Rust table.
#[test]
fn requirement_05_each_mode_waits_for_whoever_it_names() {
    for (level, asks) in asks().pairs() {
        let (status, prompt, participant) = (&asks[0], &asks[1], &asks[2]);
        {
            let _case = in_case(json!({"level": level}));
            let asked = run(&waiting_book(level), "wait", json!({}), json!({}));
            assert_eq!(
                json!([asked["status"], asked["reason"], asked["outputs"]]),
                json!([status, "", {}])
            );
            assert_eq!(
                object(
                    ["kind", "prompt", "automation", "options", "participant"]
                        .into_iter()
                        .map(|key| (key.to_string(), asked["waiting"][key].clone()))
                ),
                json!({
                    "kind": status,
                    "prompt": prompt,
                    "automation": level,
                    "participant": participant,
                    "options": [{"id": "proceed", "label": "Continue"}]
                })
            );
            let done = call("resume", json!([asked, {"option": "proceed"}]));
            assert_eq!(
                json!([done["status"], done["outputs"]]),
                json!(["completed", {"n": 1}])
            );
        }
    }
    for level in ["", "automated"] {
        let done = run(&waiting_book(level), "wait", json!({}), json!({}));
        assert_eq!(
            json!([done["status"], done["outputs"]]),
            json!(["completed", {"n": 1}])
        );
    }
}

/// 05. All four modes run on the Rust table.
#[test]
fn requirement_05_a_seat_plays_all_four_modes() {
    for level in ["", "automated", "manual", "assisted", "adjudicated"] {
        {
            let _case = in_case(json!({"level": level}));
            let engine = one_room(
                &waiting_book(level),
                &format!("mode-{}", if level.is_empty() { "unsaid" } else { level }),
                Value::Null,
                Dice::Faces(vec![]),
            );
            let table = engine.clone();
            let waits = asks().has(level);
            assert_eq!(
                engine.act("pc", "wait", json!({}))["outcome"]["id"],
                if waits { "waiting" } else { "resolved" }
            );
            assert_eq!(table.value("pc", "mark"), i64::from(!waits));
            if !waits {
                continue;
            }
            table.reload();
            let buttons = object(
                table.panel("pc")["actions"]
                    .rows()
                    .iter()
                    .map(|row| (text(&row["label"]), row["id"].clone())),
            );
            if level == "adjudicated" {
                assert!(!buttons.has("Continue"));
                denied(|| {
                    table.post(
                        "pc",
                        "/api/act",
                        json!({"op": "procedure_answer", "value": "proceed"}),
                    )
                });
                assert_eq!(table.value("pc", "mark"), 0);
                table.post(
                    "gm",
                    "/api/gm/act",
                    json!({"op": "procedure_answer", "value": "proceed"}),
                );
            } else {
                engine.act("pc", buttons["Continue"].s(), json!({}));
            }
            assert_eq!(table.value("pc", "mark"), 1);
        }
    }
}
