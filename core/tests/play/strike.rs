//! Spend one pool point to strike the other seat.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! A named point is spent, the wound is flat, and a natural 20 is not doubled.
//! React, the enemy blow, the dock clock, and hurt faces stay on the catalog engine.

use serde_json::{json, Value};

use crate::live_dice::check;
use crate::table::*;
use crate::written::*;

pub fn pool(engine: &Table, actor: &str) -> Value {
    holding(engine, "pool", actor)
}

pub fn wounds(engine: &Table, actor: &str) -> i64 {
    engine.session()["wounds"][actor].or(0).n()
}

pub fn open(shelf: &Shelf, campaign: &str, doc: &Value) -> Table {
    let doc = if doc.is_null() {
        book("strike", json!({}))
    } else {
        doc.clone()
    };
    shelf.save(json!({
        "id": "strike",
        "name": "Strike",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Slipway",
        "ruleset": "strike",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}]
    });
    shelf.table(&scene, campaign, 7, Dice::Seed(7))
}

#[test]
fn cp08_two_crews_contribute_to_one_shared_procedure() {
    let shelf = &Shelf::new();
    let contribute = construct(
        "contribute",
        "Add a section",
        json!([
            {"op": "adjust", "resource": "span", "amount": {"lit": 1}}
        ]),
        json!({}),
    );
    let roles = list(["lash", "hoist"].into_iter().map(|name| {
        construct(
            name,
            &title(name),
            json!([
                {"op": "call", "procedure": "contribute"}
            ]),
            json!({"cost": [{"resource": "effort", "amount": 1}]}),
        )
    }));
    let cross = construct(
        "cross",
        "Cross",
        json!([
            {"op": "adjust", "resource": "span", "amount": {"lit": -2}}
        ]),
        json!({"available": {"calc": "gte", "of": [{"ref": "resource.span"}, {"lit": 2}]}}),
    );
    for action in joined(&roles, json!([cross])).rows_mut() {
        action["player_action"] = json!(true);
    }
    let doc = document(
        joined(joined(json!([contribute]), &roles), json!([cross])),
        json!({
            "revision": "bridge",
            "resources": [
                {"id": "effort", "owner": "personal", "min": 0, "max": 1, "initial": 1},
                {"id": "span", "owner": "shared", "min": 0, "max": 2, "initial": 0}
            ]
        }),
    );
    let engine = open(shelf, "bridge", &doc);

    let act = |actor: &str, action: &str, command: &str| {
        engine.act(actor, action, json!({"command_id": command}));
    };

    let state = |actor: &str| {
        let view = engine.panel(actor);
        let values = object(
            view["resources"]
                .rows()
                .iter()
                .map(|r| (text(&r["id"]), r["current"].clone())),
        );
        json!([
            values["effort"],
            values["span"],
            engine.offer(actor, "cross").off("blocked")
        ])
    };

    act("ada", "lash", "a1");
    assert_eq!(state("ada"), json!([0, 1, false]));
    assert_eq!(state("bo"), json!([1, 1, false]));
    denied(|| act("ada", "hoist", "a2"));
    act("bo", "hoist", "b1");
    engine.reload();
    act("bo", "hoist", "b1");
    for actor in ["ada", "bo"] {
        assert_eq!(state(actor), json!([0, 2, true]));
    }
    act("ada", "cross", "a3");
    assert_eq!(state("bo"), json!([0, 0, false]));
}

#[test]
fn cp02_edited_face_funds_a_later_spend_only_for_its_owner() {
    let shelf = &Shelf::new();
    let mut doc = book("change_face", json!({}));
    doc["procedures"].extend(json!([
        book("open_pool", json!({}))["procedures"][0],
        book("strike", json!({}))["procedures"][0]
    ]));
    let engine = open(shelf, "smith", &doc);

    let play = |action: &str, key: &str, options: Value| {
        engine.roll_with(Dice::Faces(vec![1]));
        engine.act("ada", action, merged(json!({"command_id": key}), &options))
    };

    play("open_pool", "blank", json!({}));
    assert!(engine.offer("ada", "strike").on("blocked"));
    play("change_face", "edit", json!({}));
    play("change_face", "edit", json!({}));
    engine.reload();
    for (actor, expected) in [("ada", 2), ("bo", 1)] {
        let rows = engine.panel(actor)["resources"].clone();
        assert_eq!(by_id(&rows, "brawn")["current"], expected);
    }
    play("open_pool", "written", json!({}));
    assert_eq!(pool(&engine, "ada"), json!({"Brawn": 1}));
    assert!(engine.offer("ada", "strike").off("blocked"));
    play("strike", "spend", json!({"target": "bo"}));
    assert!(engine.offer("ada", "strike").on("blocked"));
    assert_eq!(wounds(&engine, "bo"), 0);
}

#[test]
fn cp03_reaction_allowance_changes_the_offers_after_reload() {
    let shelf = &Shelf::new();
    for allowance in [1, 2] {
        let mut doc = book("react", json!({}));
        doc["pools"]["Brawn"] = json!(allowance);
        {
            let _case = in_case(json!({"allowance": allowance}));
            let key = format!("allowance-{allowance}");
            let engine = open(shelf, &key, &doc);
            assert_eq!(
                engine.offer("ada", "react_short").on("blocked"),
                allowance < 2
            );
            engine.roll_with(Dice::Faces(vec![1]));
            let request = json!({
                "type": "kernel_action",
                "actor": "ada",
                "action": "react",
                "command_id": "guard"
            });
            press(&engine, &request);
            engine.reload();
            engine.roll_with(Dice::Faces(vec![]));
            press(&engine, &request);
            assert_eq!(pool(&engine, "ada").get_or("Brawn", 0), allowance - 1);
            assert_eq!(pool(&engine, "bo"), json!({"Brawn": allowance}));
            assert_eq!(engine.offer("ada", "react").on("blocked"), allowance == 1);
        }
    }
}

#[test]
fn cp04_lantern_changes_the_scene_and_another_characters_options() {
    let shelf = &Shelf::new();
    let mut doc = book("equip", json!({}));
    doc["zones"].push(json!({"id": "beacon", "initial": []}));
    doc["tracks"] = json!([{"id": "light", "label": "Light", "initial": 0, "min": 0, "max": 1}]);
    doc["resources"].push(json!({
        "id": "signal",
        "label": "Signal",
        "min": 0,
        "max": 1,
        "initial": 0,
        "owner": "personal"
    }));
    for (name, start, end, change) in [
        ("light", "hand", "beacon", 1),
        ("darken", "beacon", "hand", -1),
    ] {
        let mut row = construct(
            name,
            &title(name),
            json!([
                {"op": "move", "card": "lantern", "from": start, "to": end},
                {"op": "advance", "track": "light", "amount": {"lit": change}}
            ]),
            json!({}),
        );
        row["player_action"] = json!(true);
        doc["procedures"].push(&row);
    }
    let mut read = construct(
        "read",
        "Read the signal",
        json!([
            {"op": "adjust", "resource": "signal", "amount": {"lit": 1}}
        ]),
        json!({"available": {"calc": "gte", "of": [{"ref": "track.light"}, {"lit": 1}]}}),
    );
    read["player_action"] = json!(true);
    doc["procedures"].push(&read);
    let engine = open(shelf, "beacon", &doc);
    assert!(engine.offer("ada", "light").on("blocked"));
    assert!(engine.offer("bo", "read").on("blocked"));
    for action in ["equip", "light", "read", "darken"] {
        let actor = if action == "read" { "bo" } else { "ada" };
        assert!(engine.offer(actor, action).off("blocked"));
        let request = json!({
            "type": "kernel_action",
            "actor": actor,
            "action": action,
            "command_id": action
        });
        press(&engine, &request);
        engine.reload();
        press(&engine, &request);
        let lit = ["light", "read"].contains(&action);
        assert_eq!(engine.held("track", "light"), i64::from(lit));
        assert_eq!(engine.offer("bo", "read").on("blocked"), !lit);
    }
    for (actor, expected) in [("ada", 0), ("bo", 1)] {
        let rows = engine.panel(actor)["resources"].clone();
        assert_eq!(by_id(&rows, "signal")["current"], expected);
    }
}

#[test]
fn cp05_action_duration_fires_the_scheduled_event_once() {
    let shelf = &Shelf::new();
    for duration in [1, 2] {
        let mut row = construct(
            "weave",
            "Weave",
            json!([
                {"op": "advance", "track": "day", "amount": {"lit": duration}}
            ]),
            json!({}),
        );
        row["player_action"] = json!(true);
        let doc = document(
            json!([row]),
            json!({
                "revision": "loom",
                "tracks": [{"id": "day", "label": "Day", "initial": 0, "min": 0, "max": 6}],
                "events": [{"id": "sunset", "for": "narrative", "when": {"track": "day", "at": 2}}]
            }),
        );
        {
            let _case = in_case(json!({"duration": duration}));
            let key = format!("loom-{duration}");
            let engine = open(shelf, &key, &doc);
            for (command_id, count) in [("a", 1), ("a", 1), ("b", 2)] {
                engine.act("ada", "weave", json!({"command_id": command_id}));
                engine.reload();
                let state = engine.session();
                assert_eq!(
                    state.get_or("fired", json!([])),
                    if (duration * count) >= 2 {
                        json!(["sunset"])
                    } else {
                        json!([])
                    }
                );
                assert_eq!(engine.held("track", "day"), duration * count);
            }
        }
    }
}

#[test]
fn cp06_injury_and_cure_change_only_the_bound_check() {
    let shelf = &Shelf::new();

    let mut rows = json!([check("climb", "Climb"), check("listen", "Listen")]);
    for name in ["injure", "cure"] {
        let mut row = construct(
            name,
            &title(name),
            json!([
                {"op": "condition", "target": "self", "id": "sprain", "remove": name == "cure"}
            ]),
            json!({}),
        );
        row["player_action"] = json!(true);
        rows.push(&row);
    }
    let doc = document(
        rows.clone(),
        json!({
            "revision": "ridge",
            "conditions": [
                {"id": "sprain", "label": "Sprain", "modifiers": [{"target": "climb", "delta": -2}]}
            ]
        }),
    );
    let engine = open(shelf, "ridge", &doc);
    for change in ["injure", "cure"] {
        engine.act("ada", change, json!({"command_id": change}));
        engine.reload();
        for (actor, action) in [("ada", "climb"), ("ada", "listen"), ("bo", "climb")] {
            engine.roll_with(Dice::Faces(vec![4]));
            let result = engine.act(
                actor,
                action,
                json!({
                    "command_id": format!("{change}-{actor}-{action}")
                }),
            );
            assert_eq!(
                result["hit"],
                change == "cure" || actor == "bo" || action == "listen"
            );
        }
    }
}

#[test]
fn typed_other_seat_roundtrip() {
    let shelf = &Shelf::new();
    let mut row = construct(
        "share",
        "Share",
        json!([
            {"op": "call", "procedure": "give", "inputs": {}}
        ]),
        json!({}),
    );
    let mut helper = construct(
        "give",
        "Give",
        json!([
            {"op": "adjust", "resource": "grain", "target": "other", "amount": {"lit": 2}}
        ]),
        json!({}),
    );
    row["player_action"] = json!(true);
    helper["player_action"] = json!(false);
    let doc = document(
        json!([row, helper]),
        json!({
            "revision": "field",
            "resources": [
                {
                    "id": "grain",
                    "label": "Grain",
                    "min": 0,
                    "max": 5,
                    "initial": 1,
                    "owner": "personal",
                    "other_write": true,
                    "sheet": {"field": "stock"}
                }
            ]
        }),
    );
    let source = json!({
        "id": "farm",
        "name": "Farm",
        "family": "blank",
        "sheet": "written",
        "procedures": doc
    });
    let mut draft = call("import_checks", json!([source]))["draft"].clone();
    let plan = call("host_plan", json!([draft]))["plan"].clone();
    let account = "actor.resource.grain";
    let target = json!({
        "id": "bo",
        "kind": "pc",
        "location": "hall",
        "alive": true,
        "hidden": false
    });
    let view = json!({
        "actor": "actor",
        "kind": "pc",
        "location": "hall",
        "present": true,
        "alive": true,
        "ended": false,
        "seats": [target]
    });
    let play = json!({
        "kind": "play",
        "seat": "actor.seat.player",
        "action": "actor.action.share",
        "target": "bo"
    });
    let case = json!({
        "seed": 7,
        "target_view": view,
        "commands": [play, play],
        "sheet_values": {"bo": {"field": {"stock": 2}}}
    });
    let results = call("rehearse", json!([draft, case]))["receipts"].clone();
    assert_eq!(
        list(
            results
                .rows()
                .iter()
                .map(|r| &r["state"]["other_balances"]["bo"][account])
        ),
        json!([4, 5])
    );
    assert_eq!(
        results.rows().last().unwrap()["state"]["balances"][account],
        1
    );
    for change in [
        json!({"hidden": true}),
        json!({"alive": false}),
        json!({"location": "sea"}),
        json!({"id": "actor"}),
    ] {
        let denied = merged(
            &case,
            json!({
                "target_view": merged(&view, json!({"seats": [merged(&target, &change)]}))
            }),
        );
        let refusal = call("rehearse", json!([draft, denied]))["receipts"][0].clone();
        assert!(refusal.off("accepted"));
        assert!(!refusal["state"].has("other_balances"));
        assert_eq!(refusal["trace"], json!([]));
    }
    let mut recursive = draft.clone();
    let nested = by_id_mut(&mut recursive["rules"]["procedures"], "give");
    nested["steps"] = json!([
        {"op": "effect", "effect": {"op": "call", "procedure": "actor.procedure.give"}}
    ]);
    assert!(call("host_plan", json!([recursive])).off("ok"));
    let helper_rule = by_id_mut(&mut draft["rules"]["procedures"], "give");
    helper_rule["automation_level"] = json!("manual");
    assert!(call("host_plan", json!([draft])).off("ok"));
    by_id_mut(&mut draft["rules"]["procedures"], "give")["automation_level"] = json!("automated");
    draft["rules"]["resources"][0]["other_write"] = json!(false);
    assert!(call("host_plan", json!([draft])).off("ok"));
    let engine = open(shelf, "farm", &plan);
    engine.edit_sheet(
        "bo",
        json!({
            "hidden": true,
            "fields": {"stock": "private malformed value"}
        }),
    );
    assert!(engine.offer("ada", "share").off("targets"));
    assert!(denied(|| engine.act(
        "ada",
        "share",
        json!({
            "target": "bo",
            "command_id": "hidden-helper"
        })
    ))
    .contains("No available target"));
    engine.edit_sheet("bo", json!({"hidden": false, "fields": {"stock": 2}}));
    assert_eq!(
        list(
            engine.offer("ada", "share")["targets"]
                .rows()
                .iter()
                .map(|t| &t["id"])
        ),
        json!(["bo"])
    );
    for command_id in ["first", "first", "second"] {
        engine.act(
            "ada",
            "share",
            json!({"target": "bo", "command_id": command_id}),
        );
        engine.reload();
        engine.roll_with(Dice::Faces(vec![]));
        for (actor, expected) in [
            ("ada", 1),
            ("bo", if command_id == "first" { 4 } else { 5 }),
        ] {
            let rows = engine.panel(actor)["resources"].clone();
            assert_eq!(by_id(&rows, "actor.grain")["current"], expected);
        }
    }
}

#[test]
fn other_seat_adjustment_needs_permission_and_a_current_target() {
    let shelf = &Shelf::new();
    for paused in [false, true] {
        {
            let _case = in_case(json!({"paused": paused}));
            let mut steps = json!([
                {"op": "adjust", "resource": "depth", "target": "other", "amount": {"lit": 1}}
            ]);
            if paused {
                steps.insert(
                    0,
                    json!({
                        "op": "choice",
                        "as": "take",
                        "type": "boolean",
                        "options": [{"id": "yes", "label": "Yes", "value": true}]
                    }),
                );
            }
            let mut row = construct("share", "Share", steps.clone(), json!({}));
            row["player_action"] = json!(true);
            let mut doc = document(
                json!([row]),
                json!({
                    "revision": "shoals",
                    "resources": [
                        {
                            "id": "depth",
                            "label": "Depth",
                            "min": 0,
                            "max": 5,
                            "owner": "personal",
                            "initial": 1,
                            "sheet": {"field": "depth"}
                        }
                    ]
                }),
            );
            assert!(text(diagnose(&doc)).contains("another seat"));
            doc["resources"][0]["other_write"] = json!(true);
            let engine = open(shelf, &format!("share-{}", i64::from(paused)), &doc);

            let depth = |actor: &str| {
                let rows = engine.panel(actor)["resources"].clone();
                by_id(&rows, "depth")["current"].clone()
            };

            assert_eq!(
                list(
                    engine.offer("ada", "share")["targets"]
                        .rows()
                        .iter()
                        .map(|t| &t["id"])
                ),
                json!(["bo"])
            );
            let mut request = json!({
                "type": "kernel_action",
                "actor": "ada",
                "action": "share",
                "target": "bo",
                "command_id": "share-1"
            });
            for invalid in ["ada", "ghost"] {
                denied(|| {
                    press(
                        &engine,
                        &merged(
                            &request,
                            json!({
                                "target": invalid,
                                "command_id": invalid
                            }),
                        ),
                    )
                });
            }
            if paused {
                press(&engine, &request);
                engine.reload();
                engine.roll_with(Dice::Faces(vec![]));
                assert!(engine.pending().truthy());
                assert_eq!(json!([depth("ada"), depth("bo")]), json!([1, 1]));
                let actions = engine.panel("ada")["actions"].clone();
                let answer = actions
                    .rows()
                    .iter()
                    .find(|r| r["id"].s().starts_with("answer-"))
                    .map(|r| r["id"].clone())
                    .unwrap();
                assert!(!list(
                    engine.panel("bo")["actions"]
                        .rows()
                        .iter()
                        .map(|r| &r["id"])
                )
                .has(&answer));
                request = json!({
                    "type": "kernel_action",
                    "actor": "ada",
                    "action": answer,
                    "command_id": "answer-1"
                });
                denied(|| {
                    press(
                        &engine,
                        &merged(
                            &request,
                            json!({
                                "actor": "bo",
                                "command_id": "wrong-seat"
                            }),
                        ),
                    )
                });
                assert!(engine.pending().truthy());
            }
            engine.edit_sheet("bo", json!({"hidden": true}));
            engine.edit_sheet(
                "bo",
                json!({"fields": {"depth": "private malformed value"}}),
            );
            assert!(
                denied(|| press(&engine, &merged(&request, json!({"command_id": "hidden"}))))
                    .contains("No available target")
            );
            engine.edit_sheet("bo", json!({"hidden": false}));
            if !paused {
                assert!(denied(|| press(
                    &engine,
                    &merged(
                        &request,
                        json!({
                            "command_id": "invalid-sheet"
                        })
                    )
                ))
                .contains("No available target"));
            }
            engine.edit_card("bo", |card| drop(card.drop_key("fields")));
            assert_eq!(depth("bo"), 1);
            press(&engine, &request);
            press(&engine, &request);
            assert_eq!(json!([depth("ada"), depth("bo")]), json!([1, 2]));
        }
    }
}

#[test]
fn the_author_selects_cost_die_and_exceptional_faces() {
    let shelf = &Shelf::new();
    let cases = json!([
        [1, 1, {}, 3],
        [6, 7, {}, 0],
        [2, 5, {"auto_hit": 2}, 3],
        [5, 4, {"auto_miss": 5}, 0]
    ]);
    for (index, row) in cases.rows().iter().enumerate() {
        {
            let _case = in_case(json!({"face": row[0]}));
            let mut doc = book("strike", json!({}));
            doc["pool"] = json!({"Tide": 3});
            doc["procedures"][0]["steps"] = json!([merged(
                json!({
                    "op": "strike",
                    "attribute": "Tide",
                    "sides": 6,
                    "cost": 2,
                    "ac": row[1],
                    "damage": 3
                }),
                &row[2]
            )]);
            let engine = open(shelf, &format!("tide-{index}"), &doc);
            engine.roll_with(Dice::Faces(vec![row[0].n()]));
            assert!(engine.offer("ada", "strike").off("blocked"));
            let request = json!({
                "type": "kernel_action",
                "actor": "ada",
                "action": "strike",
                "target": "bo",
                "command_id": "wave"
            });
            press(&engine, &request);
            press(&engine, &request);
            assert_eq!(wounds(&engine, "bo"), row[3]);
            assert_eq!(pool(&engine, "ada"), json!({"Tide": 1}));
            assert_eq!(pool(&engine, "bo"), json!({"Tide": 3}));
            assert_eq!(list(engine.thrown().rows().iter()), json!([row[0]]));
            assert!(engine.offer("ada", "strike")["blocked"].has("Tide x1"));
            denied(|| press(&engine, &merged(&request, json!({"command_id": "short"}))));
            let restored = engine.reopened_with(Dice::Faces(vec![]));
            assert_eq!(wounds(&restored, "bo"), row[3]);
            assert_eq!(pool(&restored, "ada"), json!({"Tide": 1}));
            assert_eq!(restored.session()["tape"].len(), 1);
        }
    }
}

#[test]
fn a_stale_or_invented_target_is_refused_before_payment() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "stale-target", &Value::Null);
    let targets = engine.offer("ada", "strike")["targets"].clone();
    assert_eq!(
        list(targets.rows().iter().map(|item| &item["id"])),
        json!(["bo"])
    );
    for (key, target) in ["ghost", "bo"].into_iter().enumerate() {
        if target == "bo" {
            engine.edit_sheet("bo", json!({"hidden": true}));
            assert_eq!(engine.offer("ada", "strike")["targets"], json!([]));
        }
        assert!(denied(|| engine.act(
            "ada",
            "strike",
            json!({
                "target": target,
                "command_id": format!("deny-{key}")
            })
        ))
        .contains("No available target"));
        assert_eq!(pool(&engine, "ada"), json!({"Brawn": 1}));
        assert_eq!(engine.thrown().len(), 0);
    }
}

#[test]
fn authored_pool_key_survives_import_offers_and_live_payment() {
    let shelf = &Shelf::new();
    let mut doc = book("strike", json!({}));
    doc["pool"] = json!({"Tide": 1});
    doc["procedures"][0]["steps"][0]["attribute"] = json!("Tide");
    doc["procedures"][1]["steps"][0]["attribute"] = json!("Ebb");
    let engine = open(shelf, "tide", &doc);
    assert!(engine.offer("ada", "strike").off("blocked"));
    assert!(engine.offer("ada", "strike_bare")["blocked"].has("Ebb x1"));
    engine.act(
        "ada",
        "strike",
        json!({"target": "bo", "command_id": "tide-bo"}),
    );
    assert_eq!(pool(&engine, "ada"), json!({}));
    assert_eq!(pool(&engine, "bo"), json!({"Tide": 1}));
    assert_eq!(wounds(&engine, "bo"), 1);
}

#[test]
fn the_compiler_strikes_and_the_pin_keeps_a_branch() {
    let shelf = &Shelf::new();
    let doc = book("strike", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let mut profile = json!({
        "id": "strike",
        "name": "Strike",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut imported = call("import_checks", json!([profile]));
    let steps = by_id(&imported["draft"]["rules"]["procedures"], "strike")["steps"].clone();
    assert_eq!(
        steps[0]["effect"],
        json!({
            "op": "strike",
            "attribute": "Brawn",
            "damage": 1,
            "ac": 10,
            "check": {"cost": 1, "sides": 20, "auto_hit": 20, "auto_miss": 1}
        })
    );
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let mut branched = book("strike", json!({}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [{"op": "strike", "attribute": "Brawn", "damage": 1, "ac": 10}]
        }
    ]);
    profile["procedures"] = branched.clone();
    imported = call("import_checks", json!([profile]));
    assert_eq!(imported["scope"], "procedure_document");
    assert_eq!(diagnose(&branched), json!([]));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"],
        "strike"
    );
    let engine = open(shelf, "strike-branched", &branched);
    let struck = engine.act(
        "ada",
        "strike",
        json!({
            "target": "bo",
            "command_id": "strike-branched"
        }),
    );
    assert_eq!(struck["outcome"]["id"], "resolved");
    assert_eq!(wounds(&engine, "bo"), 1);
    assert_eq!(wounds(&engine, "ada"), 0);
}

#[test]
fn the_pin_keeps_a_branch_that_takes_its_first_arm() {
    let shelf = &Shelf::new();
    let doc = book("strike", json!({}));
    let mut profile = json!({
        "id": "strike",
        "name": "Strike",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut branched = book("strike", json!({}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"lit": true, "type": "boolean"},
            "then": [{"op": "strike", "attribute": "Brawn", "damage": 1, "ac": 10}]
        }
    ]);
    profile["procedures"] = branched.clone();
    let imported = call("import_checks", json!([profile]));
    assert_eq!(imported["scope"], "procedure_document");
    assert_eq!(diagnose(&branched), json!([]));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"],
        "strike"
    );
    let engine = open(shelf, "strike-branched", &branched);
    let struck = engine.act(
        "ada",
        "strike",
        json!({
            "target": "bo",
            "command_id": "strike-branched"
        }),
    );
    assert_eq!(struck["outcome"]["id"], "resolved");
    assert_eq!(wounds(&engine, "bo"), 1);
    assert_eq!(wounds(&engine, "ada"), 0);
}

#[test]
fn a_new_campaign_wounds_the_other_seat_and_leaves_their_pool() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "strike-rust", &Value::Null);
    let offer = engine.offer("ada", "strike");
    let bare = engine.offer("ada", "strike_bare");
    assert_eq!(offer["target"], "other");
    assert!(offer.off("blocked"));
    assert_eq!(bare["blocked"], unaffordable_pool("Finesse", 1, 0));
    assert_eq!(pool(&engine, "ada"), json!({"Brawn": 1}));
    assert_eq!(pool(&engine, "bo"), json!({"Brawn": 1}));

    let before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "ada",
            "strike",
            json!({
                "target": "ada",
                "command_id": "strike-self"
            }),
        )
    });
    assert!(aimed.to_lowercase().contains("another actor"));
    assert_eq!(engine.game(), before);

    let missing = denied(|| engine.act("ada", "strike", json!({"command_id": "strike-none"})));
    assert!(missing.to_lowercase().contains("no target"));
    assert_eq!(engine.game(), before);

    let unpaid = denied(|| {
        engine.act(
            "ada",
            "strike_bare",
            json!({
                "target": "bo",
                "command_id": "strike-bare"
            }),
        )
    });
    assert_eq!(unpaid, unaffordable_pool("Finesse", 1, 0));
    assert_eq!(engine.game(), before);
    assert_eq!(pool(&engine, "ada"), json!({"Brawn": 1}));
    assert_eq!(pool(&engine, "bo"), json!({"Brawn": 1}));
    assert_eq!(wounds(&engine, "bo"), 0);

    let struck = engine.act(
        "ada",
        "strike",
        json!({"target": "bo", "command_id": "strike-bo"}),
    );
    assert_eq!(struck["outcome"]["id"], "resolved");
    let natural = engine.thrown().rows().last().unwrap().n();
    assert_ne!(natural, 1);
    assert!(natural >= 10);
    assert_eq!(pool(&engine, "ada"), json!({}));
    assert_eq!(pool(&engine, "bo"), json!({"Brawn": 1}));
    assert_eq!(wounds(&engine, "ada"), 0);
    assert_eq!(wounds(&engine, "bo"), 1);
    assert_eq!(engine.sheet("ada")["hp"], 10);
    assert_eq!(engine.sheet("bo")["hp"], 10);

    engine.replays();

    let restored = engine.reopened_with(Dice::Faces(vec![1]));
    assert_eq!(pool(&restored, "ada"), json!({}));
    assert_eq!(pool(&restored, "bo"), json!({"Brawn": 1}));
    assert_eq!(wounds(&restored, "bo"), 1);
}
