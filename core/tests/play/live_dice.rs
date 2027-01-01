//! A seated custom die rolls its authored faces, and a condition modifies only its action.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

fn omen_row() -> Value {
    json!({
        "id": "omen",
        "label": "Omen",
        "faces": [
            {"value": {"number": 99}, "weight": 1},
            {"value": {"symbol": "omen"}, "weight": 1}
        ]
    })
}

pub fn check(name: &str, label: &str) -> Value {
    let mut row = construct(
        name,
        label,
        json!([
            {"op": "roll", "as": "roll", "count": {"lit": 1}, "sides": 6, "against": {"lit": 4}},
            {
                "op": "set",
                "name": "success",
                "type": "boolean",
                "value": {
                    "calc": "gte",
                    "of": [{"read": "roll", "reading": "margin"}, {"lit": 0}]
                }
            }
        ]),
        json!({"outputs": [{"name": "success", "type": "boolean"}]}),
    );
    row["player_action"] = json!(true);
    row.clone()
}

fn mark(duration: &Value) -> Value {
    let mut row = construct(
        "mark",
        "Mark",
        json!([{"op": "condition", "id": "frightened", "target": "self", "duration": duration}]),
        json!({}),
    );
    row["player_action"] = json!(true);
    row.clone()
}

fn omen() -> Value {
    let mut row = check("omen-check", "Omen");
    row["steps"][0]["instrument"] = json!("omen");
    row.clone()
}

fn book(rows: &Value, revision: &str, more: Value) -> Value {
    document(
        rows.clone(),
        merged(
            json!({
                "revision": revision,
                "conditions": [
                    {
                        "id": "frightened",
                        "label": "Frightened",
                        "modifiers": [{"target": "search", "delta": -2}]
                    }
                ]
            }),
            &more,
        ),
    )
}

fn conditions(engine: &Table) -> Value {
    engine.session()["conditions"].or(json!([]))
}

fn seat(body: &Value, name: &str, faces: &Value) -> Table {
    one_room(body, name, Value::Null, Dice::Faces(as_faces(faces)))
}

#[test]
fn a_custom_die_uses_the_tables_dice_for_its_faces() {
    let body = document(
        json!([omen()]),
        json!({"revision": "omen", "instruments": [omen_row()]}),
    );
    assert!(!diagnose(&body).truthy());
    let engine = seat(&body, "omen-live", &json!([1]));
    assert_eq!(engine.offers("pc")["omen-check"], "");
    engine.act("pc", "omen-check", json!({}));
    assert_eq!(
        engine.session()["tape"].rows().last().unwrap()["faces"],
        json!([99])
    );
}

#[test]
fn a_symbol_face_reaches_the_tape() {
    let body = document(
        json!([omen()]),
        json!({"revision": "omen-symbol", "instruments": [omen_row()]}),
    );
    let engine = seat(&body, "omen-symbol", &json!([2]));
    assert!(engine.act("pc", "omen-check", json!({})).off("hit"));
    assert_eq!(
        engine.session()["tape"].rows().last().unwrap()["faces"],
        json!(["omen"])
    );
}

#[test]
fn a_condition_modifies_its_action_and_leaves_the_others_open() {
    let body = book(
        &json!([
            check("search", "Search"),
            check("look", "Look"),
            mark(&json!({"turns": 1}))
        ]),
        "frightened",
        json!({}),
    );
    assert!(!diagnose(&body).truthy());
    let engine = seat(&body, "frightened-live", &json!([4, 4]));
    let offered = json!({"search": "", "look": "", "mark": ""});
    assert_eq!(merged(engine.offers("pc"), &offered), engine.offers("pc"));
    engine.act("pc", "mark", json!({}));
    assert_eq!(merged(engine.offers("pc"), &offered), engine.offers("pc"));
    assert!(engine.act("pc", "search", json!({})).off("hit"));
    assert!(engine.act("pc", "look", json!({})).on("hit"));
    assert_eq!(*engine.thrown().rows().last().unwrap(), 4);
}

fn frightened(turns: i64, name: &str) -> Table {
    let body = book(
        &json!([check("search", "Search"), mark(&json!({"turns": turns}))]),
        &format!("frightened-{turns}"),
        json!({}),
    );
    seat(&body, name, &json!(vec![4; 9]))
}

/// A four ties the target of four, unless the condition takes two away.
fn search(engine: &Table) -> Value {
    engine.set_out(vec![4]);
    engine.act("pc", "search", json!({}))["hit"].clone()
}

/// 04. Custom faces, a condition modifier, and one-turn expiry survive a reload.
#[test]
fn custom_faces_a_condition_modifier_and_one_turn_expiry_survive_a_reload() {
    let rows = json!([
        omen(),
        check("search", "Search"),
        mark(&json!({"turns": 1}))
    ]);
    let body = book(&rows, "survive", json!({"instruments": [omen_row()]}));
    assert!(!diagnose(&body).truthy());
    let mut engine = seat(&body, "survive-reload", &json!([1]));
    engine.act("pc", "omen-check", json!({}));
    engine = engine.reopened();
    assert_eq!(
        engine.session()["tape"].rows().last().unwrap()["faces"],
        json!([99])
    );

    engine.act("pc", "mark", json!({}));
    engine = engine.reopened();
    assert_eq!(conditions(&engine)[0]["duration"]["turns"], 1);
    assert!(!search(&engine).truthy());
    engine.act("pc", "end-turn", json!({}));
    engine = engine.reopened();
    assert_eq!(conditions(&engine), json!([]));
    assert!(search(&engine).truthy());
}

#[test]
fn a_one_turn_condition_expires_across_save_and_reload() {
    let mut engine = frightened(1, "frightened-expire");
    engine.act("pc", "mark", json!({}));
    engine = engine.reopened();
    assert!(!search(&engine).truthy());
    let ticked = call("tick", json!([engine.session()]));
    assert_eq!(ticked["conditions"], json!([]));
    assert!(ticked["events"]
        .rows()
        .iter()
        .any(|event| event["expired"] == "frightened"));
    engine.act("pc", "end-turn", json!({}));
    let events = engine.session()["events"].clone();
    assert!(events
        .rows()
        .iter()
        .any(|event| event["expired"] == "frightened"));
    engine = engine.reopened();
    assert_eq!(conditions(&engine), json!([]));
    assert!(search(&engine).truthy());
}

#[test]
fn a_saved_condition_counts_down_one_turn_at_a_time() {
    let mut engine = frightened(2, "frightened-two");
    engine.act("pc", "mark", json!({}));
    engine = engine.reopened();
    engine.act("pc", "end-turn", json!({}));
    engine = engine.reopened();
    assert!(!search(&engine).truthy());
    assert_eq!(conditions(&engine)[0]["duration"]["turns"], 1);
    engine.act("pc", "end-turn", json!({}));
    engine = engine.reopened();
    assert!(search(&engine).truthy());
    assert_eq!(conditions(&engine), json!([]));
}

#[test]
fn a_condition_held_until_removed_survives_ticks_and_reload() {
    let body = book(
        &json!([mark(&json!({"until": "removed"}))]),
        "until",
        json!({}),
    );
    let mut saved = serde_json::from_str::<Value>(
        &run(&body, "mark", json!({"actor": "pc"}), json!({}))["session"].to_string(),
    )
    .unwrap();
    for _ in 0..2 {
        saved = call("tick", json!([saved]))["session"].clone();
    }
    assert_eq!(saved["conditions"][0]["id"], "frightened");
    assert_eq!(
        saved["conditions"][0]["duration"],
        json!({"until": "removed"})
    );
}
