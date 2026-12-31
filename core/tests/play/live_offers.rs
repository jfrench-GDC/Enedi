//! Live Rust offers for family instruments, repeat rolls, explosions and targets.
//!
//! A seat offers a known family call, a Storyteller roll, a repeat
//! threshold and an exploding numeric die. Unknown calls, ignored family keys,
//! private steps, a condition aimed at another seat, and a hidden or unpermitted
//! target stay refused.

use serde_json::{json, Value};

use crate::live_dice::check;
use crate::table::*;
use crate::written::*;

fn player(proc_id: &str, label: &str, steps: &Value, kwargs: Value) -> Value {
    let mut row = construct(proc_id, label, steps.clone(), kwargs.clone());
    row["player_action"] = json!(true);
    row.clone()
}

fn family_check(proc_id: &str, dc: i64, call: &str) -> Value {
    player(
        proc_id,
        "Check",
        &json!([
            {
                "op": "roll",
                "as": "die",
                "count": {"lit": 1},
                "sides": 20,
                "instrument": "family",
                "family": "d20",
                "call": call,
                "with": {"modifier": {"lit": 1}, "dc": {"lit": dc}}
            },
            {
                "op": "set",
                "name": "success",
                "type": "boolean",
                "value": {"calc": "gt", "of": [{"read": "die", "reading": "hit"}, {"lit": 0}]}
            }
        ]),
        json!({"outputs": [{"name": "success", "type": "boolean"}]}),
    )
}

fn storyteller_roll() -> Value {
    player(
        "pool",
        "Pool",
        &json!([
            {
                "op": "roll",
                "as": "check",
                "count": {"lit": 3},
                "sides": 10,
                "instrument": "storyteller",
                "mode": "successes",
                "difficulty": {"lit": 6},
                "again": 10,
                "cancel_ones": false,
                "botch": false
            },
            {
                "op": "set",
                "name": "success",
                "type": "boolean",
                "value": {
                    "calc": "gte",
                    "of": [{"read": "check", "reading": "successes"}, {"lit": 1}]
                }
            }
        ]),
        json!({"outputs": [{"name": "success", "type": "boolean"}]}),
    )
}

fn open(shelf: &Shelf, campaign: &str, doc: &Value, party: &Value) -> Table {
    shelf.save(json!({
        "id": "offers",
        "name": "Offers",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Hall",
        "ruleset": "offers",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party.or(json!([
            {"id": "ada", "name": "Ada", "hp": 10},
            {"id": "bo", "name": "Bo", "hp": 10}
        ]))
    });
    shelf.table(&scene, campaign, 7, Dice::Own)
}

#[test]
fn a_family_check_is_offered_played_retried_and_reloaded() {
    let shelf = &Shelf::new();
    let doc = document(
        json!([family_check("check", 12, "check")]),
        json!({"revision": "family-check"}),
    );
    let mut engine = open(
        shelf,
        "family-hit",
        &doc,
        &json!([{"id": "ada", "name": "Ada", "hp": 10}]),
    );
    engine.roll_with(Dice::Faces(vec![12; 9]));
    let offer = engine.offer("ada", "check");
    assert_eq!(offer["blocked"], "");
    assert_eq!(offer["target"], "self");
    let request = json!({
        "type": "kernel_action",
        "actor": "ada",
        "action": "check",
        "command_id": "family-1"
    });
    let result = press(&engine, &request);
    assert!(result.on("hit"));
    assert_eq!(result["roll"], 12);
    engine = engine.reopened_with_same_dice();
    press(&engine, &request);
    assert_eq!(engine.thrown().len(), 1);
    assert_eq!(list(engine.tape().rows().iter().cloned()), json!([[12]]));

    let miss = open(
        shelf,
        "family-miss",
        &document(
            json!([family_check("check", 20, "check")]),
            json!({"revision": "family-miss"}),
        ),
        &json!([{"id": "ada", "name": "Ada", "hp": 10}]),
    );
    miss.roll_with(Dice::Faces(vec![5; 9]));
    let missed = miss.act("ada", "check", json!({"command_id": "family-miss"}));
    assert!(missed.off("hit"));
    assert_eq!(missed["roll"], 5);
}

#[test]
fn an_unknown_family_call_does_not_draw() {
    let shelf = &Shelf::new();
    let doc = document(
        json!([family_check("check", 12, "not-a-call")]),
        json!({"revision": "unknown-call"}),
    );
    let engine = open(
        shelf,
        "unknown-call",
        &doc,
        &json!([{"id": "ada", "name": "Ada", "hp": 10}]),
    );
    engine.roll_with(Dice::Faces(vec![]));
    assert!(engine.offer("ada", "check").on("blocked"));
    denied(|| engine.act("ada", "check", json!({"command_id": "unknown-1"})));
    assert_eq!(engine.thrown(), json!([]));
    assert!(!engine.tape().truthy());
}

#[test]
fn a_storyteller_roll_is_offered_and_keeps_its_faces() {
    let shelf = &Shelf::new();
    let doc = document(
        json!([storyteller_roll()]),
        json!({"revision": "story-pool"}),
    );
    let mut engine = open(
        shelf,
        "story-pool",
        &doc,
        &json!([{"id": "ada", "name": "Ada", "hp": 10}]),
    );
    engine.roll_with(Dice::Faces(vec![10, 8, 3]));
    assert_eq!(engine.offer("ada", "pool")["blocked"], "");
    let request = json!({
        "type": "kernel_action",
        "actor": "ada",
        "action": "pool",
        "command_id": "story-1"
    });
    let result = press(&engine, &request);
    assert!(result.on("hit"));
    engine = engine.reopened_with_same_dice();
    press(&engine, &request);
    assert_eq!(engine.thrown().len(), 3);
    assert_eq!(
        list(engine.tape().rows().iter().cloned()),
        json!([[10, 8, 3]])
    );
}

#[test]
fn repeat_and_exploding_numeric_rolls_stay_offered() {
    let shelf = &Shelf::new();

    let mut again = check("tide", "Tide");
    again["steps"][0].update(json!({"again": 5, "against": {"lit": 13}}));
    let mut explode = check("burst", "Burst");
    explode["steps"][0].update(json!({"explode": true, "against": {"lit": 10}}));
    let mut tide = open(
        shelf,
        "tide-offer",
        &document(json!([again]), json!({"revision": "tide"})),
        &json!([{"id": "ada", "name": "Ada", "hp": 10}]),
    );
    tide.roll_with(Dice::Faces(vec![5, 6, 2]));
    assert_eq!(tide.offer("ada", "tide")["blocked"], "");
    let request = json!({
        "type": "kernel_action",
        "actor": "ada",
        "action": "tide",
        "command_id": "tide-1"
    });
    let result = press(&tide, &request);
    assert_eq!(result["roll"], 13);
    assert!(result.on("hit"));
    tide = tide.reopened_with_same_dice();
    press(&tide, &request);
    assert_eq!(tide.thrown().len(), 3);

    let burst = open(
        shelf,
        "burst-offer",
        &document(json!([explode]), json!({"revision": "burst"})),
        &json!([{"id": "ada", "name": "Ada", "hp": 10}]),
    );
    burst.roll_with(Dice::Faces(vec![6, 4]));
    assert_eq!(burst.offer("ada", "burst")["blocked"], "");
    let blown = burst.act("ada", "burst", json!({"command_id": "burst-1"}));
    assert_eq!(blown["roll"], 10);
    assert!(blown.on("hit"));
}

#[test]
fn a_hidden_other_write_and_a_foreign_condition_stay_refused() {
    let shelf = &Shelf::new();
    let share = player(
        "share",
        "Share",
        &json!([{"op": "adjust", "resource": "depth", "target": "other", "amount": {"lit": 1}}]),
        json!({}),
    );
    let hexed = player(
        "hex",
        "Hex",
        &json!([{"op": "condition", "id": "sprain", "target": "bo"}]),
        json!({}),
    );
    let cure = player(
        "brace",
        "Brace",
        &json!([{"op": "condition", "id": "sprain", "target": "self"}]),
        json!({}),
    );
    let doc = document(
        json!([share, hexed, cure]),
        json!({
            "revision": "targets",
            "resources": [
                {
                    "id": "depth",
                    "label": "Depth",
                    "min": 0,
                    "max": 5,
                    "owner": "personal",
                    "initial": 1,
                    "other_write": true,
                    "sheet": {"field": "depth"}
                }
            ],
            "conditions": [{"id": "sprain", "label": "Sprain"}]
        }),
    );
    let engine = open(shelf, "targets", &doc, &Value::Null);
    engine.edit_sheet("ada", json!({"fields": {"depth": 1}}));
    engine.edit_sheet("bo", json!({"fields": {"depth": 1}}));
    assert_eq!(
        list(
            engine.offer("ada", "share")["targets"]
                .rows()
                .iter()
                .map(|row| &row["id"])
        ),
        json!(["bo"])
    );
    assert!(engine.offer("ada", "hex").on("blocked"));
    assert_eq!(engine.offer("ada", "brace")["blocked"], "");
    denied(|| engine.act("ada", "hex", json!({"command_id": "hex-1"})));
    assert!(!engine.session()["conditions"].truthy());
    engine.act("ada", "brace", json!({"command_id": "brace-1"}));
    let owners = list(
        engine.session()["conditions"]
            .or(json!([]))
            .rows()
            .iter()
            .map(|row| &row["owner"]),
    );
    assert_eq!(owners, json!(["ada"]));

    engine.edit_sheet("bo", json!({"hidden": true}));
    engine.edit_sheet(
        "bo",
        json!({"fields": {"depth": "private malformed value"}}),
    );
    let hidden = engine.offer("ada", "share");
    assert_eq!(hidden["targets"], json!([]));
    assert!(hidden.on("blocked"));
    assert!(denied(|| engine.act(
        "ada",
        "share",
        json!({"target": "bo", "command_id": "hidden-1"})
    ))
    .contains("No available target"));
    assert_eq!(engine.sheet("ada")["fields"]["depth"], 1);
}
