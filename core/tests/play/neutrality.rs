//! Exercise the installed Rust executor through the real seat and shipped catalogue.

use serde_json::{json, Value};

use crate::live_dice::check;
use crate::table::*;
use crate::written::*;

#[test]
fn recursive_extra_faces_are_requested_once_per_command() {
    let mut row = check("tide", "Tide");
    row["steps"][0].update(json!({"again": 5, "against": {"lit": 13}}));
    let engine = one_room(
        &document(json!([row]), json!({"revision": "tide"})),
        "tide-roll",
        Value::Null,
        Dice::Faces(vec![]),
    );
    engine.roll_with(Dice::Faces(vec![5, 6, 2]));
    let offer = engine.panel("pc");
    assert!(by_id(&offer["actions"], "tide").off("blocked"));
    let command =
        json!({"type": "kernel_action", "actor": "pc", "action": "tide", "command_id": "wave"});
    let result = press(&engine, &command);
    assert_eq!(result["roll"], 13);
    assert!(result.on("hit"));
    press(&engine, &command);
    assert_eq!(list(engine.tape().rows().iter()), json!([[5], [6], [2]]));
    assert_eq!(engine.thrown().len(), 3);
}

#[test]
fn repeat_rolls_keep_separate_draws_and_retries() {
    let mut row = check("pulse", "Pulse");
    row["outputs"] = json!([]);
    row["steps"] = json!([{"op": "repeat", "max": 2, "steps": [row["steps"][0]]}]);
    let engine = one_room(
        &document(json!([row]), json!({"revision": "pulse"})),
        "pulse-roll",
        Value::Null,
        Dice::Faces(vec![]),
    );
    engine.roll_with(Dice::Faces(vec![2, 4]));
    let command =
        json!({"type": "kernel_action", "actor": "pc", "action": "pulse", "command_id": "twice"});
    press(&engine, &command);
    press(&engine, &command);
    assert_eq!(list(engine.tape().rows().iter()), json!([[2], [4]]));
    assert_eq!(engine.thrown().len(), 2);
}

#[test]
fn invalid_explosion_and_private_nested_roll_do_not_draw() {
    for (key, changes) in [
        ("loop", json!({"again": 1})),
        ("secret", json!({"visibility": "gm"})),
    ] {
        {
            let _case = in_case(json!({"key": key}));
            let mut row = check(key, "Pulse");
            row["steps"][0].update(&changes);
            row["outputs"] = json!([]);
            row["steps"] = json!([{"op": "repeat", "max": 2, "steps": [row["steps"][0]]}]);
            let engine = one_room(
                &document(json!([row]), json!({"revision": key})),
                &format!("{}{}", key, "-roll"),
                Value::Null,
                Dice::Faces(vec![]),
            );
            let offer = engine.panel("pc");
            assert!(by_id(&offer["actions"], key).on("blocked"));
            denied(|| engine.act("pc", key, json!({})));
            assert_eq!(engine.thrown(), json!([]));
        }
    }
}

#[test]
fn cp01_renamed_dice_game_changes_reward_and_next_offer() {
    let play = |key: &str, difficulty: i64| {
        let mut cast = check("sound", "Sound the water");
        cast["steps"][0]["against"] = json!({"lit": difficulty});
        cast["steps"].push(json!({
            "op": "branch",
            "when": {"ref": "success"},
            "then": [{"op": "adjust", "resource": key, "amount": {"lit": 1}}],
            "else": []
        }));
        let mut sail = construct(
            "cross",
            "Cross the bar",
            json!([{"op": "adjust", "resource": key, "amount": {"lit": -1}}]),
            json!({
                "available": {
                    "calc": "gte",
                    "of": [{"ref": format!("{}{}", "resource.", key)}, {"lit": 1}]
                }
            }),
        );
        sail["player_action"] = json!(true);
        let doc = document(
            json!([cast, sail]),
            json!({
                "revision": "shoals",
                "resources": [
                    {
                        "id": key,
                        "label": "Depth",
                        "min": 0,
                        "max": 3,
                        "initial": 0,
                        "owner": "personal"
                    }
                ]
            }),
        );
        let engine = one_room(
            &doc,
            &format!("shoals-{key}-{difficulty}"),
            Value::Null,
            Dice::Faces(vec![]),
        );
        engine.roll_with(Dice::Faces(vec![4; 9]));

        let state = || {
            let view = engine.panel("pc");
            let depth = &by_id(&view["resources"], key)["current"];
            let cross = by_id(&view["actions"], "cross");
            json!([depth, cross.off("blocked")])
        };

        assert_eq!(state(), json!([0, false]));
        let request = json!({
            "type": "kernel_action",
            "actor": "pc",
            "action": "sound",
            "command_id": "cast"
        });
        let result = press(&engine, &request);
        press(&engine, &request);
        assert_eq!(engine.thrown().len(), 1);
        json!([result["hit"], state()])
    };

    for key in ["tide", "reaction", "spot"] {
        {
            let _case = in_case(json!({"key": key}));
            assert_eq!(play(key, 4), json!([true, [1, true]]));
            assert_eq!(play(key, 5), json!([false, [0, false]]));
        }
    }
}

#[test]
fn cp09_a_missing_face_consumer_blocks_import() {
    let mut doc = book("change_face", json!({}));
    let step = &mut doc["procedures"][0]["steps"][0];
    step.drop_key("resource");
    assert!(denied(|| call(
        "import_checks",
        json!([
            {
                "id": "shoals",
                "name": "Shoals",
                "family": "blank",
                "sheet": "written",
                "runtime_status": "procedures",
                "built_in": false,
                "procedures": doc
            }
        ])
    ))
    .contains("/resource"));
}

#[test]
fn custom_sheet_seed_is_exact_and_never_overwrites_a_paid_balance() {
    let mut row = construct(
        "launch",
        "Launch",
        json!([{"op": "adjust", "resource": "depth", "amount": {"lit": -1}}]),
        json!({"available": {"calc": "gte", "of": [{"ref": "resource.depth"}, {"lit": 1}]}}),
    );
    row["player_action"] = json!(true);
    let doc = document(
        json!([row]),
        json!({
            "revision": "soundings",
            "resources": [
                {
                    "id": "depth",
                    "label": "Crew",
                    "owner": "personal",
                    "initial": 0,
                    "min": 0,
                    "max": 9,
                    "sheet": {"field": "sounding"}
                },
                {
                    "id": "sounding",
                    "label": "Depth",
                    "owner": "personal",
                    "initial": 8,
                    "min": 0,
                    "max": 9
                }
            ]
        }),
    );
    let engine = one_room(&doc, "soundings", Value::Null, Dice::Faces(vec![]));
    engine.edit_sheet(
        "pc",
        json!({"fields": {"sounding": 2, "depth": 7, "Sounding": 9}}),
    );

    let balances = |host: &Table| {
        let view = host.panel("pc");
        object(
            view["resources"]
                .rows()
                .iter()
                .map(|r| (text(&r["id"]), r["current"].clone())),
        )
    };

    assert_eq!(balances(&engine), json!({"depth": 2, "sounding": 8}));
    let request = json!({
        "type": "kernel_action",
        "actor": "pc",
        "action": "launch",
        "command_id": "launch-1"
    });
    press(&engine, &request);
    assert_eq!(balances(&engine)["depth"], 1);
    let restored = engine.reopened();
    restored.edit_card("pc", |card| card["fields"]["sounding"] = json!(6));
    press(&restored, &request);
    assert_eq!(balances(&restored), json!({"depth": 1, "sounding": 8}));

    let edited = one_room(&doc, "soundings-edit", Value::Null, Dice::Faces(vec![]));
    edited.edit_sheet(
        "pc",
        json!({"fields": {"sounding": 2, "depth": 7, "Sounding": 9}}),
    );
    assert_eq!(balances(&edited), json!({"depth": 2, "sounding": 8}));
    edited.edit_card("pc", |card| card["fields"]["sounding"] = json!(5));
    assert_eq!(balances(&edited)["depth"], 5);
    edited.act("pc", "launch", json!({"command_id": "launch-edit"}));
    assert_eq!(balances(&edited)["depth"], 4);
    let reloaded = edited.reopened();
    reloaded.edit_card("pc", |card| card["fields"]["sounding"] = json!(6));
    reloaded.act("pc", "launch", json!({"command_id": "launch-edit"}));
    assert_eq!(balances(&reloaded), json!({"depth": 4, "sounding": 8}));
}

#[test]
fn cp08_acquire_reshuffle_play_and_reload_an_original_deck() {
    let move_ = |source: &str, destination: &str| {
        json!({
            "op": "move",
            "from": source,
            "to": destination,
            "card": {"type": "card", "lit": "sounder"}
        })
    };

    let buy = construct(
        "recruit",
        "Recruit",
        json!([
            move_("quay", "spent"),
            {
                "op": "draw",
                "from": "stack",
                "to": "crew",
                "as": "drawn",
                "reshuffle_from": "spent"
            }
        ]),
        json!({"cost": [{"resource": "stores", "amount": 1}]}),
    );
    let play = construct(
        "survey",
        "Survey",
        json!([
            move_("crew", "aboard"),
            {"op": "adjust", "resource": "charts", "amount": {"lit": 1}}
        ]),
        json!({}),
    );
    for mut row in [buy.clone(), play.clone()] {
        row["player_action"] = json!(true);
    }
    let doc = document(
        json!([buy, play]),
        json!({
            "revision": "shoals-deck",
            "resources": [
                {"id": "stores", "min": 0, "max": 3, "initial": 2, "owner": "shared"},
                {"id": "charts", "min": 0, "max": 3, "initial": 0, "owner": "shared"}
            ],
            "zones": list(["quay", "spent", "stack", "crew", "aboard"].into_iter().map(|key| json!({
                "id": key,
                "initial": if key == "quay" { json!(["sounder"]) } else { json!([]) }
            })))
        }),
    );
    let host = one_room(&doc, "shoals-deck", Value::Null, Dice::Faces(vec![]));

    let status = || {
        let view = host.panel("pc");
        json!([
            common(
                &set(view["actions"]
                    .rows()
                    .iter()
                    .filter(|a| a.off("blocked"))
                    .map(|a| &a["id"])),
                &set(["recruit", "survey"])
            ),
            object(
                view["resources"]
                    .rows()
                    .iter()
                    .map(|r| (text(&r["id"]), r["current"].clone()))
            )
        ])
    };

    assert_eq!(
        status(),
        json!([set(["recruit"]), {"stores": 2, "charts": 0}])
    );
    let request =
        json!({"type": "kernel_action", "actor": "pc", "action": "recruit", "command_id": "r1"});
    press(&host, &request);
    host.reload();
    press(&host, &request);
    assert_eq!(
        status(),
        json!([set(["survey"]), {"stores": 1, "charts": 0}])
    );
    denied(|| press(&host, &merged(&request, json!({"command_id": "r2"}))));
    press(
        &host,
        &merged(&request, json!({"action": "survey", "command_id": "s1"})),
    );
    assert_eq!(status(), json!([[], {"stores": 1, "charts": 1}]));
    assert_eq!(host.session()["zones"]["aboard"], json!(["sounder"]));
}

#[test]
fn weighted_expansion_uses_rust_faces_and_persists_the_original_draws() {
    let mut row = check("chart", "Chart");
    row["steps"][0].update(json!({
        "instrument": "shoal",
        "explode": true,
        "against": {"lit": 19}
    }));
    let mut doc = document(json!([row]), json!({"revision": "weighted"}));
    doc["instruments"] = json!([
        {
            "id": "shoal",
            "faces": [
                {"value": {"number": 1}, "weight": 2},
                {"value": {"number": 9}, "weight": 1}
            ]
        }
    ]);
    let host = one_room(&doc, "weighted", Value::Null, Dice::Faces(vec![]));
    host.roll_with(Dice::Faces(vec![3, 3, 2]));
    let request =
        json!({"type": "kernel_action", "actor": "pc", "action": "chart", "command_id": "w1"});
    let result = press(&host, &request);
    assert!(result.on("hit"));
    assert_eq!(result["roll"], 19);
    assert_eq!(host.thrown().len(), 3);
    let restored = host.reopened();
    press(&restored, &request);
    assert_eq!(list(restored.tape().rows().iter()), json!([[9], [9], [1]]));
}

#[test]
fn invalid_instruments_refuse_before_drawing_or_paying() {
    let die = json!({
        "id": "shoal",
        "faces": [{"value": {"number": 2}}, {"value": {"number": 8}}]
    });
    for (i, (dice, threshold)) in [
        (json!([]), 8),
        (json!([die, die]), 8),
        (json!([die]), 2),
        (json!([die]), 9),
        (
            json!([{"id": "shoal", "faces": [{"value": {"symbol": "crest"}}]}]),
            8,
        ),
        (
            json!([{"id": "shoal", "faces": [{"value": {"number": 8}, "weight": 0}]}]),
            8,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        {
            let _case = in_case(json!({"case": i}));
            let mut row = check("sound", "Sound");
            row["steps"][0].update(json!({"instrument": "shoal", "again": threshold}));
            row["cost"] = json!([{"resource": "stores", "amount": 1}]);
            let mut doc = document(
                json!([row]),
                json!({
                    "revision": "invalid",
                    "resources": [
                        {"id": "stores", "min": 0, "max": 3, "initial": 2, "owner": "shared"}
                    ]
                }),
            );
            doc["instruments"] = dice.clone();
            let host = one_room(
                &doc,
                &format!("invalid-{i}"),
                Value::Null,
                Dice::Faces(vec![]),
            );
            assert!(by_id(&host.panel("pc")["actions"], "sound")["blocked"].truthy());
            denied(|| host.act("pc", "sound", json!({})));
            assert_eq!(host.panel("pc")["resources"][0]["current"], 2);
            assert_eq!(host.thrown(), json!([]));
        }
    }
}

#[test]
fn shipped_ash_ledger_replays_success_miss_and_refusal() {
    let shelf = &Shelf::new();
    shelf.stock("ash-ledger");
    for (seed, face, success) in [(9, 15, true), (1, 5, false)] {
        {
            let _case = in_case(json!({"seed": seed}));
            let key = format!("bell-{seed}");
            let scene = json!({
                "id": key,
                "title": "Belfry",
                "ruleset": "ash-ledger",
                "starting_location": "hall",
                "locations": [{"id": "hall", "name": "Hall"}],
                "party": list(["ada", "bo"].into_iter().map(|name| json!({
                    "id": name,
                    "name": title(name),
                    "hp": 10
                })))
            });
            let engine = shelf.table(&scene, &key, seed, Dice::Seed(seed as u32));
            let before = object(
                ["ada", "bo"]
                    .into_iter()
                    .map(|who| (who.to_string(), engine.panel(who))),
            );
            let bell = by_id(&before["ada"]["actions"], "check-1");
            assert_eq!(bell["blocked"], "");
            assert_eq!(bell["targets"], json!([]));
            let spec = json!({
                "type": "kernel_action",
                "actor": "ada",
                "action": "check-1",
                "command_id": "ring"
            });
            denied(|| {
                press(
                    &engine,
                    &merged(&spec, json!({"target": "bo", "command_id": "denied"})),
                )
            });
            assert_eq!(engine.thrown().len(), 0);
            let result = press(&engine, &spec);
            assert_eq!(
                json!([result["roll"], result["hit"]]),
                json!([face, success])
            );
            let restored = engine.reopened();
            press(&restored, &spec);
            assert_eq!(
                list(restored.tape().rows().iter().cloned()),
                json!([[face]])
            );
            let after = object(
                ["ada", "bo"]
                    .into_iter()
                    .map(|who| (who.to_string(), restored.panel(who))),
            );
            for (who, view) in after.pairs() {
                let mut view = view.clone();
                assert_eq!(
                    view.drop_key("rolled")["rolls"][0]["dice"],
                    json!([{"sides": 20, "face": face}])
                );
                assert_eq!(view, before[who]);
            }
            engine.replays();
        }
    }
}

#[test]
fn studio_check_publishes_the_same_rule_rehearsed_and_played() {
    let mut profile = shipped_book("ash-ledger");
    profile["procedures"]["procedures"][0]["steps"][0]["again"] = json!(18);
    let bundle = call("bundle", json!([profile]));
    assert!(bundle.on("ok"), "{}", bundle["diagnostics"]);
    let mut draft = serde_json::from_str::<Value>(&bundle["draft"].to_string()).unwrap();
    for difficulty in [20, 21] {
        {
            let _case = in_case(json!({"difficulty": difficulty}));
            let rows = draft["rules"]["values"].rows_mut().iter_mut();
            let mut rows = rows.filter(|row| row["owner"] == "actor" && row["id"] == "check-1");
            rows.next().expect("the check")["initial"]["number"] = json!(difficulty);
            let plan = call("host_plan", json!([draft]));
            assert!(plan.on("ok"), "{}", plan["diagnostics"]);
            let host = one_room(
                &plan["plan"],
                &format!("bell-published-{difficulty}"),
                Value::Null,
                Dice::Faces(vec![]),
            );
            host.roll_with(Dice::Faces(vec![18, 2]));
            let result = host.act("pc", "check-1", json!({"command_id": "published"}));
            assert_eq!(
                json!([result["roll"], result["hit"]]),
                json!([20, difficulty == 20])
            );
        }
    }
}

#[test]
fn explicit_track_binding_survives_compilation_and_never_reads_a_same_named_field() {
    let mut spend = construct(
        "sail",
        "Sail",
        json!([{"op": "adjust", "resource": "wind", "amount": {"lit": -1}}]),
        json!({"available": {"calc": "gte", "of": [{"ref": "resource.wind"}, {"lit": 1}]}}),
    );
    spend["player_action"] = json!(true);
    let doc = document(
        json!([spend]),
        json!({
            "revision": "r1",
            "resources": [
                {
                    "id": "wind",
                    "label": "Wind",
                    "owner": "personal",
                    "initial": 3,
                    "min": 0,
                    "max": 5,
                    "sheet": {"track": "reserve"}
                }
            ]
        }),
    );
    let draft = call(
        "import_checks",
        json!([
            {
                "id": "crossing",
                "name": "Crossing",
                "family": "blank",
                "sheet": "written",
                "procedures": doc
            }
        ]),
    )["draft"]
        .clone();
    let plan = call(
        "host_plan",
        json!([serde_json::from_str::<Value>(&draft.to_string()).unwrap()]),
    );
    assert!(plan.on("ok"), "{}", plan["diagnostics"]);
    assert_eq!(
        plan["plan"]["resources"][0]["sheet"],
        json!({"track": "reserve"})
    );
    for (value, expected) in [(json!(0), 0), (json!(2), 2), (Value::Null, 3)] {
        {
            let _case = in_case(json!({"value": value}));
            let host = one_room(
                &plan["plan"],
                &format!("crossing-{expected}"),
                Value::Null,
                Dice::Faces(vec![]),
            );
            host.edit_sheet("pc", json!({"fields": {"reserve": 5}}));
            host.edit_sheet(
                "pc",
                json!({
                    "tracks": if value.is_null() { json!({}) } else { json!({"reserve": value}) }
                }),
            );
            let view = host.panel("pc");
            assert_eq!(view["resources"][0]["current"], expected);
            assert_eq!(
                by_id(&view["actions"], "sail")["blocked"].truthy(),
                expected == 0
            );
            if expected != 0 {
                host.act("pc", "sail", json!({"command_id": "depart"}));
                assert_eq!(host.panel("pc")["resources"][0]["current"], expected - 1);
            }
        }
    }
}

/// M2.0: party custom fields seed the seated balance and survive replay.
#[test]
fn party_custom_fields_survive_construction_refusal_and_replay() {
    let shelf = &Shelf::new();

    let mut spend = check("sound", "Sound");
    spend["cost"] = json!([{"resource": "sounding", "amount": 1}]);
    spend["available"] = json!({"calc": "gte", "of": [{"ref": "resource.sounding"}, {"lit": 1}]});
    let doc = document(
        json!([spend]),
        json!({
            "revision": "tide-fields",
            "resources": [
                {
                    "id": "sounding",
                    "label": "Sounding",
                    "owner": "personal",
                    "initial": 0,
                    "min": 0,
                    "max": 9,
                    "sheet": {"field": "tide"}
                }
            ]
        }),
    );
    let party = json!([
        {"id": "mara", "name": "Mara", "fields": {"tide": 1}},
        {"id": "bo", "name": "Bo", "fields": {"tide": 0}}
    ]);
    let scene = json!({
        "id": "tide-fields",
        "title": "The sounding",
        "ruleset": "tide-fields",
        "starting_location": "quay",
        "locations": [{"id": "quay", "name": "Quay"}],
        "party": party
    });
    {
        shelf.save(json!({
            "id": "tide-fields",
            "name": "Tide Fields",
            "family": "blank",
            "procedures": doc,
            "procedures_intent": "replace"
        }));
        let engine = shelf.table(&scene, "tide-fields", 1, Dice::Seed(1));
        assert_eq!(engine.sheet("mara")["fields"], json!({"tide": 1}));
        assert_eq!(engine.sheet("bo")["fields"], json!({"tide": 0}));
        let mara = engine.panel("mara");
        let bo = engine.panel("bo");
        assert_eq!(by_id(&mara["resources"], "sounding")["current"], 1);
        assert_eq!(by_id(&bo["resources"], "sounding")["current"], 0);
        assert!(!by_id(&mara["actions"], "sound")["blocked"].truthy());
        assert!(by_id(&bo["actions"], "sound")["blocked"].truthy());
        let before = engine.game();
        denied(|| engine.act("bo", "sound", json!({"command_id": "unaffordable"})));
        assert_eq!(engine.game(), before);
        assert_eq!(engine.thrown(), json!([]));
        engine.replays();
        let restored = engine.reopened();
        assert_eq!(restored.sheet("bo")["fields"], json!({"tide": 0}));
        assert!(by_id(&restored.panel("bo")["actions"], "sound")["blocked"].truthy());
    }
}

/// M2.0: party custom tracks seed the seated balance, including zero.
#[test]
fn party_custom_tracks_survive_construction_and_seed_the_bound_balance() {
    let shelf = &Shelf::new();

    let mut spend = construct(
        "sail",
        "Sail",
        json!([{"op": "adjust", "resource": "wind", "amount": {"lit": -1}}]),
        json!({"available": {"calc": "gte", "of": [{"ref": "resource.wind"}, {"lit": 1}]}}),
    );
    spend["player_action"] = json!(true);
    let doc = document(
        json!([spend]),
        json!({
            "revision": "track-fields",
            "resources": [
                {
                    "id": "wind",
                    "label": "Wind",
                    "owner": "personal",
                    "initial": 3,
                    "min": 0,
                    "max": 5,
                    "sheet": {"track": "reserve"}
                }
            ]
        }),
    );
    let scene = json!({
        "id": "track-fields",
        "title": "Crossing",
        "ruleset": "track-fields",
        "starting_location": "quay",
        "locations": [{"id": "quay", "name": "Quay"}],
        "party": [
            {"id": "mara", "name": "Mara", "tracks": {"reserve": 2}},
            {"id": "bo", "name": "Bo", "tracks": {"reserve": 0}}
        ]
    });
    {
        shelf.save(json!({
            "id": "track-fields",
            "name": "Track Fields",
            "family": "blank",
            "procedures": doc,
            "procedures_intent": "replace"
        }));
        let engine = shelf.table(&scene, "track-fields", 1, Dice::Own);
        assert_eq!(engine.sheet("mara")["tracks"], json!({"reserve": 2}));
        assert_eq!(engine.sheet("bo")["tracks"], json!({"reserve": 0}));
        let mara = engine.panel("mara");
        let bo = engine.panel("bo");
        assert_eq!(by_id(&mara["resources"], "wind")["current"], 2);
        assert_eq!(by_id(&bo["resources"], "wind")["current"], 0);
        assert!(!by_id(&mara["actions"], "sail")["blocked"].truthy());
        assert!(by_id(&bo["actions"], "sail")["blocked"].truthy());
    }
}

/// M2.0: choosing a blank-book character keeps custom fields the seat reads.
#[test]
fn character_choice_keeps_custom_fields_on_the_seated_sheet() {
    let shelf = &Shelf::new();

    let mut spend = check("sound", "Sound");
    spend["cost"] = json!([{"resource": "sounding", "amount": 1}]);
    spend["available"] = json!({"calc": "gte", "of": [{"ref": "resource.sounding"}, {"lit": 1}]});
    let doc = document(
        json!([spend]),
        json!({
            "revision": "tide-choice",
            "resources": [
                {
                    "id": "sounding",
                    "label": "Sounding",
                    "owner": "personal",
                    "initial": 0,
                    "min": 0,
                    "max": 9,
                    "sheet": {"field": "tide"}
                }
            ]
        }),
    );
    let scene = json!({
        "id": "tide-choice",
        "title": "The sounding",
        "ruleset": "tide-choice",
        "starting_location": "quay",
        "locations": [{"id": "quay", "name": "Quay"}],
        "party": [{"id": "pc", "name": "Traveller", "fields": {"tide": 0}}]
    });
    {
        shelf.save(json!({
            "id": "tide-choice",
            "name": "Tide Choice",
            "family": "blank",
            "procedures": doc,
            "procedures_intent": "replace",
            "creation": {
                "version": 1,
                "title": "A sailor",
                "starts": {},
                "sections": [
                    {
                        "id": "soundings",
                        "title": "Soundings",
                        "kind": "ratings",
                        "key": "fields",
                        "items": [{"name": "tide", "min": 0, "max": 9}]
                    }
                ]
            },
            "characters": [{"id": "mara", "name": "Mara", "fields": {"tide": 1}}]
        }));
        let engine = shelf.table(&scene, "tide-choice", 1, Dice::Own);
        assert!(!engine.sheet("pc")["sheet_chosen"].truthy());
        engine.post(
            "pc",
            "/api/character/choose",
            json!({"mode": "premade", "id": "mara", "sheet": null}),
        );
        let chosen = engine.sheet("pc");
        assert_eq!(chosen["fields"], json!({"tide": 1}));
        let view = engine.panel("pc");
        assert_eq!(by_id(&view["resources"], "sounding")["current"], 1);
        assert!(!by_id(&view["actions"], "sound")["blocked"].truthy());
    }
}
