//! Rules an author names, on the installed runtime with Python play switched off.
//!
//! A step reads the balance its author chose. A balance that merely shares a name
//! with an older game's rule is unrelated in a book that names its sources.

use serde_json::{json, Value};

use crate::strike;
use crate::strike::pool;
use crate::strike::wounds;
use crate::table::*;
use crate::written::*;

fn balance(name: &str, initial: i64, more: Value) -> Value {
    merged(
        json!({
            "id": name,
            "label": title(name),
            "min": 0,
            "max": 20,
            "initial": initial,
            "owner": "personal"
        }),
        &more,
    )
}

fn action_of(name: &str, steps: &Value, more: Value) -> Value {
    merged(
        construct(name, &title(name), steps.clone(), more.clone()),
        json!({"player_action": true}),
    )
}

fn book(actions: &Value, older: bool, sections: Value) -> Value {
    let mut doc = document(
        actions.clone(),
        merged(json!({"revision": "named-rules"}), &sections),
    );
    if !older {
        doc["binding_version"] = json!(2);
    }
    doc.clone()
}

fn faults(doc: &Value) -> Value {
    list(
        publication_errors(doc)
            .rows()
            .iter()
            .map(|row| json!([row["path"], row["message"]])),
    )
}

fn strike(more: Value) -> Value {
    action_of(
        "strike",
        &json!([merged(
            json!({
                "op": "strike",
                "attribute": "Tide",
                "damage": 2,
                "ac": 10,
                "cost": 1,
                "sides": 20
            }),
            &more
        )]),
        json!({}),
    )
}

fn act(engine: &Table, action: &str, faces: &Value, command: &str, more: Value) -> Value {
    engine.roll_with(Dice::Faces(as_faces(faces)));
    engine.act(
        "ada",
        action,
        merged(
            json!({"command_id": (if command.is_empty() { action } else { command })}),
            &more,
        ),
    )
}

fn wound_of(shelf: &Shelf, name: &str, doc: &Value, face: i64) -> i64 {
    let engine = strike::open(shelf, name, doc);
    act(
        &engine,
        "strike",
        &json!([face]),
        "",
        json!({"target": "bo"}),
    );
    act(
        &engine,
        "strike",
        &json!([face]),
        "",
        json!({"target": "bo"}),
    );
    let restored = engine.reopened_with(Dice::Faces(vec![]));
    assert_eq!(wounds(&restored, "bo"), wounds(&engine, "bo"));
    assert_eq!(pool(&restored, "ada"), json!({"Tide": 2}));
    wounds(&restored, "bo")
}

#[test]
fn a_strike_is_lowered_only_by_the_balance_it_names() {
    let shelf = &Shelf::new();
    for (index, (penalty, balances, wound)) in [
        (json!("dread"), json!([balance("dread", 3, json!({}))]), 0),
        (json!("murk"), json!([balance("murk", 3, json!({}))]), 0),
        (json!("dread"), json!([balance("dread", 2, json!({}))]), 2),
        (
            json!("dread"),
            json!([
                balance("dread", 0, json!({})),
                balance("omen", 9, json!({}))
            ]),
            2,
        ),
        (Value::Null, json!([balance("omen", 9, json!({}))]), 2),
    ]
    .into_iter()
    .enumerate()
    {
        {
            let _case = in_case(json!({"index": index}));
            let more = if penalty.truthy() {
                json!({"penalty": penalty})
            } else {
                json!({})
            };
            let mut doc = book(
                &json!([strike(more.clone())]),
                false,
                json!({"resources": balances}),
            );
            doc["pool"] = json!({"Tide": 3});
            assert_eq!(wound_of(shelf, &format!("named-{index}"), &doc, 12), wound);
        }
    }
}

#[test]
fn an_older_book_keeps_the_balance_its_strike_always_read() {
    let shelf = &Shelf::new();
    let mut doc = book(
        &json!([strike(json!({}))]),
        true,
        json!({"resources": [balance("omen", 3, json!({}))]}),
    );
    doc["pool"] = json!({"Tide": 3});
    assert_eq!(wound_of(shelf, "older-strike", &doc, 12), 0);
}

#[test]
fn a_strike_cannot_name_a_balance_the_book_lacks() {
    assert!(list(
        faults(&book(
            &json!([strike(json!({"penalty": "dread"}))]),
            false,
            json!({})
        ))
        .rows()
        .iter()
        .map(|row| &row[0])
    )
    .has("procedures.strike.steps.0.penalty"));
}

#[test]
fn a_botch_is_told_apart_from_a_miss() {
    let shelf = &Shelf::new();
    let pool = action_of(
        "pool",
        &json!([
            {
                "op": "roll",
                "as": "dice",
                "count": {"lit": 3},
                "sides": 10,
                "mode": "successes",
                "success_at": 7,
                "cancel_ones": true,
                "botch": true
            },
            {"op": "adjust", "resource": "tally", "set": {"read": "dice", "reading": "margin"}}
        ]),
        json!({}),
    );
    for (name, faces, older, tally) in [
        ("botch", json!([1, 1, 8]), false, -1),
        ("miss", json!([2, 3, 4]), false, 0),
        ("hit", json!([1, 8, 9]), false, 1),
        ("older", json!([1, 1, 8]), true, 0),
    ] {
        {
            let _case = in_case(json!({"case": name}));
            let doc = book(
                &json!([pool]),
                older,
                json!({"resources": [balance("tally", 5, json!({"min": -5}))]}),
            );
            let engine = strike::open(shelf, &format!("pool-{name}"), &doc);
            act(&engine, "pool", &faces, "", json!({}));
            assert_eq!(held(&engine, "tally", "ada"), tally);
        }
    }
}

fn held(engine: &Table, name: &str, actor: &str) -> Value {
    let rows = engine.panel(actor)["resources"].clone();
    by_id(&rows, name)["current"].clone()
}

#[test]
fn only_an_older_book_rolls_by_one_familys_rules() {
    let check = action_of(
        "check",
        &json!([
            {
                "op": "roll",
                "as": "die",
                "count": {"lit": 1},
                "sides": 20,
                "instrument": "family",
                "family": "d20",
                "call": "check",
                "with": {"dc": {"lit": 12}}
            }
        ]),
        json!({}),
    );
    let pool = action_of(
        "pool",
        &json!([
            {
                "op": "roll",
                "as": "die",
                "count": {"lit": 3},
                "sides": 10,
                "instrument": "storyteller",
                "mode": "successes",
                "difficulty": {"lit": 6}
            }
        ]),
        json!({}),
    );
    for action in [check.clone(), pool.clone()] {
        let path = format!("procedures.{}.steps.0.instrument", text(&action["id"]));
        assert!(list(
            faults(&book(&json!([action]), false, json!({})))
                .rows()
                .iter()
                .map(|row| &row[0])
        )
        .has(&path));
        assert!(!list(
            faults(&book(&json!([action]), true, json!({})))
                .rows()
                .iter()
                .map(|row| &row[0])
        )
        .has(&path));
    }
}

fn hexes(allowed: bool) -> Value {
    book(
        &json!([
            action_of(
                "hex",
                &json!([
                    {"op": "condition", "id": "sprain", "target": "other", "duration": {"turns": 2}}
                ]),
                json!({})
            ),
            action_of(
                "mend",
                &json!([
                    {"op": "condition", "id": "sprain", "target": "other", "remove": true}
                ]),
                json!({})
            )
        ]),
        false,
        json!({"conditions": [{"id": "sprain", "label": "Sprain", "other_write": allowed}]}),
    )
}

fn afflicted(engine: &Table) -> Value {
    list(
        engine.session()["conditions"]
            .or(json!([]))
            .rows()
            .iter()
            .map(|row| &row["owner"]),
    )
}

#[test]
fn a_permitted_condition_reaches_the_other_seat_and_can_be_cured() {
    let shelf = &Shelf::new();
    let engine = strike::open(shelf, "hexes", &hexes(true));
    let offer = engine.offer("ada", "hex");
    assert_eq!(
        json!([
            offer["blocked"],
            list(offer["targets"].rows().iter().map(|row| &row["id"]))
        ]),
        json!(["", ["bo"]])
    );
    act(&engine, "hex", &json!([]), "", json!({"target": "bo"}));
    act(&engine, "hex", &json!([]), "", json!({"target": "bo"}));
    engine.reload();
    engine.roll_with(Dice::Faces(vec![]));
    assert_eq!(afflicted(&engine), json!(["bo"]));
    engine.edit_sheet("bo", json!({"hidden": true}));
    assert!(denied(|| act(
        &engine,
        "mend",
        &json!([]),
        "mend-unseen",
        json!({"target": "bo"})
    ))
    .contains("No available target"));
    assert_eq!(afflicted(&engine), json!(["bo"]));
    engine.edit_sheet("bo", json!({"hidden": false}));
    act(&engine, "mend", &json!([]), "", json!({"target": "bo"}));
    assert_eq!(afflicted(&engine), json!([]));
}

#[test]
fn a_condition_without_permission_stops_publication_and_play() {
    let shelf = &Shelf::new();
    let doc = hexes(false);
    assert!(
        list(faults(&doc).rows().iter().map(|row| &row[0])).has("procedures.hex.steps.0.target")
    );
    let engine = strike::open(shelf, "no-hexes", &doc);
    assert!(engine.offer("ada", "hex").on("blocked"));
    denied(|| act(&engine, "hex", &json!([]), "", json!({"target": "bo"})));
    assert_eq!(afflicted(&engine), json!([]));
}
