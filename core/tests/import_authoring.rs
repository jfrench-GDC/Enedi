use enedi_core::compile;
use enedi_core::document::compile_bundle;
use enedi_core::migration::import_checks;
use enedi_core::rehearsal::rehearse;
use serde_json::{json, Value};

fn profile(body: Value) -> Value {
    json!({
        "family": "blank",
        "sheet": "written",
        "name": "Bell",
        "procedures": body
    })
}

fn check(extra: Value) -> Value {
    let mut steps = vec![
        json!({"op":"roll","as":"roll","count":{"lit":1},"sides":20,"against":{"lit":14},"source":"Character"}),
        json!({"op":"set","name":"success","type":"boolean","value":{"calc":"gte","of":[{"read":"roll","reading":"margin"},{"lit":0}]}}),
    ];
    if let Some(rows) = extra.as_array() {
        steps.extend(rows.iter().cloned());
    }
    json!({
        "version": 1,
        "revision": "1",
        "procedures": [{
            "id": "check-1",
            "label": "Check",
            "player_action": true,
            "inputs": [{"name":"actor","type":"entity"}],
            "outputs": [{"name":"success","type":"boolean"}],
            "steps": steps
        }]
    })
}

fn draft(body: Value) -> Value {
    import_checks(&profile(body)).expect("import")["draft"].clone()
}

fn play(body: Value, position: usize, answer: Option<&str>) -> Value {
    let mut commands = vec![
        json!({"kind":"play","seat":"actor.seat.player","action":"actor.action.check-1","positions":[position]}),
    ];
    if let Some(option) = answer {
        commands
            .push(json!({"kind":"answer","seat":"actor.seat.player","ticket":1,"option":option}));
    }
    let case = json!({"seed":1,"commands":commands});
    let rules = serde_json::from_value(draft(body)).unwrap();
    rehearse(&rules, serde_json::from_value(case).unwrap()).unwrap()
}

#[test]
fn custom_faces_are_read_by_position_and_a_symbol_cannot_be_a_check() {
    let mut body = check(json!([]));
    body["instruments"] = json!([{
        "id": "omen",
        "label": "Omen",
        "faces": [
            {"value": {"number": 10}, "weight": 1},
            {"value": {"number": 14}, "weight": 1},
            {"value": {"number": 30}, "weight": 3}
        ]
    }]);
    body["procedures"][0]["steps"][0]["instrument"] = json!("omen");
    body["procedures"][0]["steps"][0]["sides"] = json!(3);
    let low = play(body.clone(), 1, None)["receipts"][0].clone();
    let high = play(body.clone(), 3, None)["receipts"][0].clone();
    assert_eq!(low["outputs"]["success"], false);
    assert_eq!(
        low["trace"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row.get("value").is_some())
            .unwrap()["value"],
        10
    );
    assert_eq!(high["outputs"]["success"], true);
    assert_eq!(high["captures"]["roll"]["faces"], json!([30]));
    body["instruments"][0]["faces"][1]["value"] = json!({"symbol": "omen"});
    let err = import_checks(&profile(body)).unwrap_err();
    assert!(err.contains("NON_NUMERIC_DIE"), "{err}");
}

#[test]
fn a_choice_answer_changes_only_its_branch_and_waits_until_answered() {
    let body = check(json!([
        {"op":"choice","as":"answer_1","type":"boolean","prompt":"Accept or refuse?",
         "options":[{"id":"accept","label":"Accept","value":true},{"id":"refuse","label":"Refuse","value":false}]},
        {"op":"branch","when":{"ref":"answer_1"},
         "then":[{"op":"adjust","resource":"hope","amount":{"lit":1}}],
         "else":[{"op":"adjust","resource":"hope","amount":{"lit":-1}}]}
    ]));
    let mut body = body;
    body["resources"] =
        json!([{"id":"hope","label":"Hope","min":0,"max":6,"initial":1,"owner":"personal"}]);
    let waiting = play(body.clone(), 10, None)["receipts"][0].clone();
    assert_eq!(waiting["pending"]["prompt"], "Accept or refuse?");
    assert_eq!(waiting["state"]["balances"]["actor.resource.hope"], 1);
    let accepted = play(body.clone(), 10, Some("accept"))["receipts"][1].clone();
    let refused = play(body, 10, Some("refuse"))["receipts"][1].clone();
    assert_eq!(accepted["outputs"]["success"], false);
    assert_eq!(accepted["state"]["balances"]["actor.resource.hope"], 2);
    assert_eq!(refused["state"]["balances"]["actor.resource.hope"], 0);
}

#[test]
fn success_applies_a_condition_and_a_miss_does_not() {
    let mut body = check(json!([
        {"op":"branch","when":{"ref":"success"},
         "then":[{"op":"condition","id":"marked","target":"self","duration":{"turns":2}}],
         "else":[]}
    ]));
    body["conditions"] = json!([{"id":"marked","label":"Marked","turns":2}]);
    let rules = serde_json::from_value(draft(body.clone())).unwrap();
    let case = json!({"seed":1,"commands":[
        {"kind":"play","seat":"actor.seat.player","action":"actor.action.check-1","positions":[14]},
        {"kind":"end_turn"},
        {"kind":"end_turn"}
    ]});
    let receipts =
        rehearse(&rules, serde_json::from_value(case).unwrap()).unwrap()["receipts"].clone();
    assert_eq!(
        receipts[0]["state"]["conditions"]["actor.condition.marked"],
        2
    );
    assert_eq!(
        receipts[1]["state"]["conditions"]["actor.condition.marked"],
        1
    );
    assert!(receipts[2]["state"]["conditions"]
        .as_object()
        .unwrap()
        .is_empty());
    let miss = play(body, 13, None)["receipts"][0].clone();
    assert!(miss["state"]["conditions"].as_object().unwrap().is_empty());
    assert_eq!(miss["outputs"]["success"], false);
}

#[test]
fn null_optional_lists_are_absent() {
    let mut body = check(json!([]));
    for key in ["values", "resources", "tracks", "conditions", "instruments"] {
        body[key] = Value::Null;
    }
    let imported = import_checks(&profile(body)).expect("null lists are the same as missing lists");
    assert_eq!(
        imported["draft"]["rules"]["procedures"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

fn linked_rules() -> Value {
    let mut source = profile(json!({
        "version": 1,
        "revision": "1",
        "resources": [{"id":"hope","label":"Hope","min":0,"max":6,"initial":2,"owner":"personal"}],
        "tracks": [{"id":"clues","label":"Clues","min":0,"max":4,"initial":1}],
        "facts": ["map"],
        "presents": {"studio_book": {"search": {"chapter":"play","entry":"bell"}}},
        "procedures": [
            {
                "id": "search",
                "label": "Search",
                "player_action": true,
                "automation_level": "automated",
                "actor": "self",
                "cost": [{"resource":"hope","amount":1}],
                "available": {"calc":"gte","of":[{"ref":"track.clues"},{"lit":1}]},
                "steps": [{"op":"call","procedure":"assist","max_depth":4,"source":"search"}]
            },
            {
                "id": "assist",
                "label": "Assist",
                "player_action": false,
                "automation_level": "automated",
                "steps": [{"op":"adjust","resource":"hope","amount":{"lit":1}}]
            },
            {
                "id": "follow",
                "label": "Follow",
                "player_action": true,
                "available": {"after":"search"},
                "steps": [{"op":"adjust","resource":"hope","amount":{"lit":1}}]
            },
            {
                "id": "recall",
                "label": "Recall",
                "player_action": true,
                "available": {"fact":"map"},
                "steps": [{"op":"adjust","resource":"hope","amount":{"lit":1}}]
            }
        ]
    }));
    source["book"] =
        json!({"play": [{"id":"bell","kind":"rule","title":"Bell","text":"Sound it."}]});
    source
}

#[test]
fn costs_guards_helpers_and_book_links_survive_import_and_compile() {
    let imported = import_checks(&linked_rules()).expect("import");
    assert!(imported["outside_scope"]
        .as_array()
        .unwrap()
        .iter()
        .any(|key| key == "book"));
    let rules = compile(&serde_json::from_value(imported["draft"].clone()).unwrap());
    assert!(rules.diagnostics.is_empty(), "{:?}", rules.diagnostics);
    let plan = rules.plan.expect("plan");
    let procedures = plan["rules"]["procedures"].as_array().unwrap();
    let search = procedures.iter().find(|row| row["id"] == "search").unwrap();
    let assist = procedures.iter().find(|row| row["id"] == "assist").unwrap();
    assert_eq!(search["costs"][0]["account"], "actor.resource.hope");
    assert_eq!(search["costs"][0]["amount"]["literal"], 1);
    assert_eq!(search["available"]["kind"], "compare");
    assert_eq!(search["available"]["left"]["read"], "actor.track.clues");
    assert_eq!(
        search["steps"][0]["effect"]["procedure"],
        "actor.procedure.assist"
    );
    assert_eq!(assist["access"], "helper");
    assert_eq!(
        procedures.iter().find(|row| row["id"] == "follow").unwrap()["available"]["procedure"],
        "actor.procedure.search"
    );
    assert_eq!(
        procedures.iter().find(|row| row["id"] == "recall").unwrap()["available"]["fact"],
        "actor.fact.map"
    );
    assert_eq!(plan["rules"]["book_links"][0]["chapter"], "play");
    assert_eq!(plan["rules"]["book_links"][0]["entry"], "bell");
    assert_eq!(
        plan["rules"]["book_links"][0]["procedure"],
        "actor.procedure.search"
    );
    assert_eq!(plan["rules"]["book_entries"][0]["id"], "bell");
    let actions = plan["rules"]["actions"].as_array().unwrap();
    assert!(actions.iter().any(|row| row["id"] == "search"));
    assert!(actions.iter().all(|row| row["id"] != "assist"));
}

#[test]
fn broken_references_are_diagnostics_and_a_manual_helper_stays_external() {
    for (pointer, replacement, code) in [
        (
            "/procedures/procedures/0/cost/0/resource",
            json!("missing"),
            "INVALID_REFERENCE",
        ),
        (
            "/procedures/procedures/0/available/of/0/ref",
            json!("track.missing"),
            "INVALID_REFERENCE",
        ),
        (
            "/procedures/procedures/0/steps/0/procedure",
            json!("ghost"),
            "INVALID_REFERENCE",
        ),
        (
            "/procedures/procedures/3/available/fact",
            json!("missing"),
            "INVALID_REFERENCE",
        ),
        (
            "/procedures/presents/studio_book/search/entry",
            json!("nope"),
            "INVALID_REFERENCE",
        ),
    ] {
        let mut source = linked_rules();
        *source.pointer_mut(pointer).unwrap() = replacement;
        let err = import_checks(&source).unwrap_err();
        assert!(err.contains(code), "{pointer} {err}");
    }
    let mut source = linked_rules();
    source["procedures"]["procedures"][1]["automation_level"] = json!("manual");
    let err = import_checks(&source).unwrap_err();
    assert!(err.contains("EXTERNAL_DECISION"), "{err}");
    assert!(!err.contains("cannot infer"), "{err}");
}

#[test]
fn an_unsupported_condition_is_refused_without_a_partial_plan() {
    let body = check(json!([
        {"op":"branch","when":{"nope":true},
         "then":[{"op":"commit"}],"else":[]}
    ]));
    let err = import_checks(&profile(body)).unwrap_err();
    assert!(err.contains("steps"), "{err}");

    let body = check(json!([
        {"op":"branch","when":{"calc":"gte","of":[{"read":"roll","reading":"margin"},{"lit":0}]},
         "then":[{"op":"commit"}],"else":[]}
    ]));
    let imported = import_checks(&profile(body)).expect("procedure branch");
    assert_eq!(imported["scope"], json!("procedure_document"));
}

fn search_source(target: i64, light: i64) -> Value {
    json!({
        "family": "blank",
        "sheet": "written",
        "name": "Paper Search",
        "rules": {"target": target},
        "character": {
            "fields": [{"id": "insight", "type": "number", "initial": 1}],
            "tracks": [{"id": "light", "initial": light}]
        },
        "world": {"places": {"room": {"name": "The room"}}},
        "procedures": {
            "version": 1,
            "revision": "paper-109",
            "resources": [
                {"id": "light", "label": "Light", "min": 0, "max": 6, "initial": light, "owner": "personal"},
                {"id": "insight", "label": "Insight", "min": 0, "max": 6, "initial": 1, "owner": "personal"},
                {"id": "clue", "label": "Clue", "min": 0, "max": 99, "initial": 0, "owner": "personal"}
            ],
            "values": [{"id": "target", "type": "number", "initial": target}],
            "procedures": [{
                "id": "search",
                "label": "Search a room",
                "player_action": true,
                "cost": [{"resource": "light", "amount": 1}],
                "outputs": [
                    {"name": "total", "type": "number"},
                    {"name": "success", "type": "boolean"},
                    {"name": "clues", "type": "number"}
                ],
                "steps": [
                    {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
                    {"op": "set", "name": "total", "type": "number", "value": {
                        "calc": "add", "of": [
                            {"read": "die", "reading": "sum"},
                            {"ref": "resource.insight"}
                        ]
                    }},
                    {"op": "compare", "as": "margin", "left": {"ref": "total"}, "right": {"ref": "value.target"}},
                    {"op": "set", "name": "success", "type": "boolean", "value": {
                        "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}]
                    }},
                    {"op": "branch", "when": {"ref": "success"}, "then": [
                        {"op": "adjust", "resource": "clue", "amount": {"lit": 1}}
                    ]},
                    {"op": "set", "name": "clues", "type": "number", "value": {"ref": "resource.clue"}},
                    {"op": "commit"}
                ]
            }]
        }
    })
}

fn play_search(source: &Value, position: usize) -> Value {
    let compiled = compile_bundle(source);
    assert_eq!(compiled["ok"], json!(true), "{}", compiled["diagnostics"]);
    let rules = serde_json::from_value(compiled["draft"].clone()).unwrap();
    let case = json!({
        "seed": 1,
        "commands": [{
            "kind": "play",
            "seat": "actor.seat.player",
            "action": "actor.action.search",
            "positions": [position]
        }]
    });
    rehearse(&rules, serde_json::from_value(case).unwrap()).unwrap()["receipts"][0].clone()
}

#[test]
fn a_sum_search_keeps_the_die_the_insight_and_the_target_apart() {
    let source = search_source(4, 1);
    let raw = serde_json::to_string(&source).unwrap();
    assert!(
        raw.contains("\"mode\":\"sum\""),
        "mode=sum stays on the document"
    );
    let compiled = compile_bundle(&source);
    assert_eq!(compiled["ok"], json!(true), "{}", compiled["diagnostics"]);
    let steps = &compiled["draft"]["rules"]["procedures"][0]["steps"];
    assert_eq!(steps[0]["op"], "sum");
    assert!(steps[0].get("against").is_none());
    assert_eq!(steps[1]["op"], "add");
    assert_eq!(steps[1]["right"]["read"], "actor.resource.insight");
    assert_eq!(steps[2]["op"], "margin");
    assert_eq!(steps[2]["right"]["read"], "settings.value.target");
    assert_eq!(steps[3]["op"], "pass");
    assert_eq!(steps[4]["op"], "when");
    assert_eq!(steps[5]["op"], "remember");
    assert!(compiled["actions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|action| action["id"] == "search"));

    // Face 3 plus Insight 1 is 4. The target is not on the roll.
    let tied = play_search(&source, 3);
    assert_eq!(tied["accepted"], json!(true), "{tied}");
    assert_eq!(tied["captures"]["die"]["faces"], json!([3]));
    assert_eq!(tied["captures"]["die"]["readings"]["sum"], json!(3));
    assert!(tied["captures"]["die"].get("against").is_none());
    assert_eq!(
        tied["captures"]["total"],
        json!({"die": 3, "bonus": 1, "total": 4})
    );
    assert_eq!(tied["captures"]["margin"]["margin"], json!(0));
    assert_eq!(tied["outputs"]["success"], json!(true));
    assert_eq!(tied["captures"]["clues"], json!(1));
    assert_eq!(tied["state"]["balances"]["actor.resource.light"], json!(0));
    assert_eq!(tied["state"]["balances"]["actor.resource.clue"], json!(1));

    let missed = play_search(&search_source(5, 1), 3);
    assert_eq!(missed["accepted"], json!(true), "{missed}");
    assert_eq!(missed["captures"]["total"]["total"], json!(4));
    assert_eq!(missed["captures"]["margin"]["margin"], json!(-1));
    assert_eq!(missed["outputs"]["success"], json!(false));
    assert_eq!(missed["captures"]["clues"], json!(0));
    assert_eq!(missed["state"]["balances"]["actor.resource.clue"], json!(0));
    assert_eq!(
        missed["state"]["balances"]["actor.resource.light"],
        json!(0)
    );
    assert_ne!(tied["outputs"]["success"], missed["outputs"]["success"]);

    let dark = play_search(&search_source(4, 0), 3);
    assert_eq!(dark["accepted"], json!(false), "{dark}");
    assert_eq!(dark["outputs"], json!({}));
    assert_eq!(dark["state"]["balances"]["actor.resource.light"], json!(0));
    assert_eq!(dark["state"]["balances"]["actor.resource.clue"], json!(0));
    assert!(
        dark["attempted_trace"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row.get("sum").is_none()),
        "a search without Light does not roll"
    );
}

#[test]
fn an_unknown_roll_mode_is_refused_before_a_missing_difficulty() {
    let body = json!({
        "version": 1,
        "revision": "1",
        "resources": [
            {"id": "light", "label": "Light", "min": 0, "max": 6, "initial": 1, "owner": "personal"}
        ],
        "procedures": [{
            "id": "search",
            "label": "Search",
            "steps": [
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sideways"},
                {"op": "adjust", "resource": "light", "amount": {"lit": 1}}
            ]
        }]
    });
    let err = import_checks(&profile(body)).unwrap_err();
    assert!(err.contains("/mode:"), "{err}");
    assert!(!err.contains("without a difficulty"), "{err}");
}

#[test]
fn a_pool_roll_the_pin_runs_is_accepted() {
    let body = json!({
        "version": 1,
        "revision": "1",
        "resources": [
            {"id": "light", "label": "Light", "min": 0, "max": 6, "initial": 1, "owner": "personal"}
        ],
        "procedures": [{
            "id": "search",
            "label": "Search",
            "steps": [
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "pool"},
                {"op": "adjust", "resource": "light", "amount": {"lit": 1}}
            ]
        }]
    });
    let imported = import_checks(&profile(body)).expect("pool roll");
    assert_eq!(imported["scope"], json!("procedure_document"));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["mode"],
        json!("pool")
    );
}

#[test]
fn a_wave3_overlay_is_accepted_as_a_procedure_document() {
    for family in [
        "d20", "fifth", "fourth", "osr", "tiny", "icrpg", "gurps", "ore",
    ] {
        let document = enedi_core::wave3::document(family).expect(family);
        let imported = import_checks(&json!({
            "family": "blank",
            "sheet": "written",
            "procedures": document,
        }))
        .unwrap_or_else(|error| panic!("{family} overlay: {error}"));
        assert_eq!(imported["scope"], json!("procedure_document"), "{family}");
        assert_eq!(
            imported["document"]["revision"],
            json!(format!("m2-{family}-wave3")),
            "{family}"
        );
    }
}

#[test]
fn a_sum_roll_without_the_separate_comparison_still_needs_a_difficulty() {
    let body = json!({
        "version": 1,
        "resources": [
            {"id": "light", "label": "Light", "min": 0, "max": 6, "initial": 1, "owner": "personal"}
        ],
        "procedures": [{
            "id": "search",
            "label": "Search",
            "steps": [
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
                {"op": "adjust", "resource": "light", "amount": {"lit": 1}}
            ]
        }]
    });
    let err = import_checks(&profile(body.clone())).unwrap_err();
    assert!(err.contains("a ruleset revision is required"), "{err}");
    assert!(!err.contains("/mode:"), "{err}");

    let mut plain = body.clone();
    plain["procedures"][0]["steps"][0]
        .as_object_mut()
        .unwrap()
        .remove("mode");
    let err = import_checks(&profile(plain)).unwrap_err();
    assert!(err.contains("a ruleset revision is required"), "{err}");

    let mut revised = body;
    revised["revision"] = json!("1");
    let err = import_checks(&profile(revised.clone())).unwrap_err();
    assert!(
        err.contains("a sum roll without a difficulty needs a comparison"),
        "{err}"
    );
    let compiled = compile_bundle(&profile(revised));
    assert_eq!(compiled["ok"], json!(false), "{compiled}");
    let paths: Vec<&str> = compiled["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["path"].as_str().unwrap_or(""))
        .collect();
    assert!(
        paths
            .iter()
            .any(|path| *path != "/procedures" && path.contains("steps")),
        "{paths:?}"
    );
}

#[test]
fn a_sum_with_an_inline_difficulty_stays_a_check() {
    let mut body = check(json!([]));
    body["procedures"][0]["steps"][0]["mode"] = json!("sum");
    let imported = draft(body);
    assert_eq!(
        imported["rules"]["procedures"][0]["steps"][0]["op"],
        "check"
    );
}

#[test]
fn a_prose_cost_stays_a_field_error_apart_from_search() {
    let compiled = compile_bundle(&json!({
        "name": "Lamp",
        "family": "blank",
        "sheet": "written",
        "procedures": {"version": 1, "procedures": []},
        "kit": {"items": {"lamp": {"id": "lamp", "name": "Lamp", "plays": [
            {"name": "Shine", "cost": "one light"}
        ]}}}
    }));
    assert_eq!(compiled["ok"], json!(false));
    let messages: Vec<&str> = compiled["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["message"].as_str().unwrap_or(""))
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.contains("prose cost")),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .all(|message| !message.contains("mode") && !message.contains("difficulty")),
        "{messages:?}"
    );
}

#[test]
fn a_declared_fact_can_be_granted_and_a_branch_cannot() {
    let body = json!({
        "version": 1,
        "revision": "m2-recall-mark",
        "facts": ["dock-barrel"],
        "resources": [
            {"id": "insight", "label": "Insight", "min": 0, "max": 9, "initial": 1, "owner": "personal"},
            {"id": "sigil", "label": "Sigil", "min": 0, "max": 1, "initial": 1, "owner": "personal"},
            {"id": "recalled", "label": "Recalled", "min": 0, "max": 1, "initial": 0, "owner": "personal"}
        ],
        "procedures": [{
            "id": "recall_mark",
            "label": "Recall the mark",
            "player_action": true,
            "actor": "self",
            "inputs": [],
            "outputs": [],
            "cost": [{"resource": "insight", "amount": 1}],
            "available": {"all": [
                {"calc": "eq", "of": [{"ref": "resource.sigil"}, {"lit": 1}]},
                {"calc": "eq", "of": [{"ref": "resource.recalled"}, {"lit": 0}]}
            ]},
            "steps": [
                {"op": "emit", "event": "learn", "for": "scenario", "payload": {"fact": "dock-barrel"}},
                {"op": "adjust", "resource": "recalled", "amount": {"lit": 1}}
            ]
        }]
    });
    let imported = draft(body.clone());
    let steps = imported["rules"]["procedures"][0]["steps"]
        .as_array()
        .unwrap();
    assert_eq!(
        steps[0]["effect"],
        json!({"op": "grant", "fact": "actor.fact.dock-barrel"})
    );
    assert_eq!(steps[1]["effect"]["op"], "adjust");
    assert_eq!(
        imported["rules"]["procedures"][0]["costs"],
        json!([{"account": "actor.resource.insight", "amount": {"literal": 1}}])
    );
    assert_eq!(
        imported["rules"]["procedures"][0]["available"],
        json!({
            "kind": "all",
            "of": [
                {"kind": "compare", "op": "eq", "left": {"read": "actor.resource.sigil"}, "right": {"literal": 1}},
                {"kind": "compare", "op": "eq", "left": {"read": "actor.resource.recalled"}, "right": {"literal": 0}}
            ]
        })
    );
    let rules = serde_json::from_value(imported).unwrap();
    let case = json!({"seed": 1, "commands": [
        {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.recall_mark"},
        {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.recall_mark"}
    ]});
    let out = rehearse(&rules, serde_json::from_value(case).unwrap()).unwrap();
    let first = &out["receipts"][0];
    assert_eq!(first["accepted"], true);
    assert_eq!(first["state"]["balances"]["actor.resource.insight"], 0);
    assert_eq!(first["state"]["balances"]["actor.resource.recalled"], 1);
    assert_eq!(first["state"]["balances"]["actor.resource.sigil"], 1);
    assert!(first["state"]["facts"]
        .as_array()
        .unwrap()
        .contains(&json!("actor.fact.dock-barrel")));
    let second = &out["receipts"][1];
    assert_eq!(second["accepted"], false);
    assert!(second["reason"]
        .as_str()
        .unwrap_or("")
        .contains("Requirement not met"));
    assert_eq!(second["state"]["balances"]["actor.resource.insight"], 0);
    assert_eq!(second["state"]["balances"]["actor.resource.recalled"], 1);
    assert_eq!(second["state"]["balances"]["actor.resource.sigil"], 1);

    let mut unread = body.clone();
    for row in unread["resources"].as_array_mut().unwrap() {
        if row["id"] == "sigil" {
            row["initial"] = json!(0);
        }
    }
    let unread_rules = serde_json::from_value(draft(unread)).unwrap();
    let unread_case = json!({"seed": 1, "commands": [
        {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.recall_mark"}
    ]});
    let unread_out = rehearse(&unread_rules, serde_json::from_value(unread_case).unwrap()).unwrap();
    let refused = &unread_out["receipts"][0];
    assert_eq!(refused["accepted"], false);
    assert!(
        refused["reason"]
            .as_str()
            .unwrap_or("")
            .contains("Requirement not met"),
        "{refused}"
    );
    assert_eq!(refused["state"]["balances"]["actor.resource.insight"], 1);
    assert_eq!(refused["state"]["balances"]["actor.resource.sigil"], 0);
    assert_eq!(refused["state"]["balances"]["actor.resource.recalled"], 0);
    assert!(!refused["state"]["facts"]
        .as_array()
        .unwrap()
        .contains(&json!("actor.fact.dock-barrel")));

    let mut missing = body.clone();
    missing["facts"] = json!([]);
    let err = import_checks(&profile(missing)).unwrap_err();
    assert!(err.contains("missing fact dock-barrel"), "{err}");

    let mut narrative = body.clone();
    narrative["procedures"][0]["steps"] = json!([
        {"op": "emit", "event": "marked", "for": "table", "payload": {}}
    ]);
    let imported = import_checks(&profile(narrative)).expect("table emit");
    assert_eq!(imported["scope"], json!("procedure_document"));

    let mut branched = check(json!([
        {"op": "branch", "when": {"ref": "success"}, "then": [
            {"op": "emit", "event": "learn", "for": "scenario", "payload": {"fact": "dock-barrel"}}
        ]}
    ]));
    branched["facts"] = json!(["dock-barrel"]);
    let imported = import_checks(&profile(branched)).expect("branched fact");
    assert_eq!(imported["scope"], json!("procedure_document"));
}

#[test]
fn a_placed_card_moves_from_the_pack_to_the_hand() {
    let body = json!({
        "version": 1,
        "revision": "m2-equip",
        "zones": [
            {"id": "pack", "initial": ["lantern"]},
            {"id": "hand", "initial": []}
        ],
        "resources": [
            {"id": "delay", "label": "Delay", "min": 0, "max": 1, "initial": 0, "owner": "personal"}
        ],
        "procedures": [{
            "id": "equip",
            "label": "Equip",
            "player_action": true,
            "actor": "self",
            "inputs": [],
            "outputs": [],
            "available": {"calc": "eq", "of": [{"ref": "resource.delay"}, {"lit": 0}]},
            "steps": [
                {"op": "move", "card": "lantern", "from": "pack", "to": "hand"},
                {"op": "adjust", "resource": "delay", "amount": {"lit": 1}}
            ]
        }]
    });
    let imported = draft(body.clone());
    assert_eq!(
        imported["rules"]["procedures"][0]["steps"][0]["effect"],
        json!({"op": "move", "card": "lantern", "from": "actor.zone.pack", "to": "actor.zone.hand"})
    );
    assert_eq!(
        imported["rules"]["procedures"][0]["steps"][1]["effect"]["op"],
        "adjust"
    );
    let rules = serde_json::from_value(imported).unwrap();
    let case = json!({"seed": 1, "commands": [
        {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.equip"},
        {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.equip"}
    ]});
    let out = rehearse(&rules, serde_json::from_value(case).unwrap()).unwrap();
    let first = &out["receipts"][0];
    assert_eq!(first["accepted"], true);
    assert_eq!(
        first["state"]["zones"]["actor.zone.hand"],
        json!(["lantern"])
    );
    assert_eq!(first["state"]["zones"]["actor.zone.pack"], json!([]));
    assert_eq!(first["state"]["balances"]["actor.resource.delay"], 1);
    let second = &out["receipts"][1];
    assert_eq!(second["accepted"], false);
    assert!(second["reason"]
        .as_str()
        .unwrap_or("")
        .contains("Requirement not met"));
    assert_eq!(
        second["state"]["zones"]["actor.zone.hand"],
        json!(["lantern"])
    );
    assert_eq!(second["state"]["balances"]["actor.resource.delay"], 1);

    let mut branched = body.clone();
    branched["procedures"][0]["steps"] = json!([{
        "op": "branch",
        "when": {"lit": true, "type": "boolean"},
        "then": [{"op": "move", "card": "lantern", "from": "pack", "to": "hand"}],
    }]);
    let imported = import_checks(&profile(branched)).expect("branched move");
    assert_eq!(imported["scope"], json!("procedure_document"));
}

#[test]
fn a_face_point_writes_brawn_on_a_blank_face() {
    let body = json!({
        "version": 1,
        "revision": "m2-change-face",
        "dice": [{
            "id": "iron",
            "cap": 1,
            "faces": [{}, {"Brawn": 1}, {}, {}]
        }],
        "resources": [
            {"id": "face_points", "label": "Face points", "min": 0, "max": 9, "initial": 1, "owner": "personal"},
            {"id": "brawn", "label": "Brawn", "min": 0, "max": 9, "initial": 1, "owner": "personal"}
        ],
        "procedures": [{
            "id": "change_face",
            "label": "Change a face",
            "player_action": true,
            "actor": "self",
            "inputs": [],
            "outputs": [],
            "cost": [{"resource": "face_points", "amount": 1}],
            "available": {"calc": "gte", "of": [{"ref": "resource.face_points"}, {"lit": 1}]},
            "steps": [
                {"op": "face", "resource": "brawn", "die": "iron", "index": 0, "attribute": "Brawn"}
            ]
        }, {
            "id": "raise_full",
            "label": "Raise a full face",
            "player_action": true,
            "actor": "self",
            "inputs": [],
            "outputs": [],
            "cost": [{"resource": "face_points", "amount": 1}],
            "available": {"calc": "gte", "of": [{"ref": "resource.face_points"}, {"lit": 1}]},
            "steps": [
                {"op": "face", "resource": "brawn", "die": "iron", "index": 1, "attribute": "Brawn"}
            ]
        }]
    });
    let imported = draft(body.clone());
    assert_eq!(
        imported["rules"]["procedures"][0]["steps"][0]["effect"],
        json!({
            "op": "face",
            "die": "actor.die.iron",
            "index": 0,
            "attribute": "Brawn",
            "cap": 1,
            "account": "actor.resource.brawn"
        })
    );
    let rules = serde_json::from_value(imported).unwrap();
    let changed = rehearse(
        &rules,
        serde_json::from_value(json!({"seed": 1, "commands": [
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.change_face"},
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.change_face"}
        ]}))
        .unwrap(),
    )
    .unwrap();
    let first = &changed["receipts"][0];
    assert_eq!(first["accepted"], true);
    assert_eq!(first["state"]["balances"]["actor.resource.face_points"], 0);
    assert_eq!(first["state"]["balances"]["actor.resource.brawn"], 2);
    assert_eq!(
        first["state"]["faces"]["actor.die.iron"][0],
        json!({"Brawn": 1})
    );
    let second = &changed["receipts"][1];
    assert_eq!(second["accepted"], false);
    assert!(second["reason"]
        .as_str()
        .unwrap_or("")
        .contains("Requirement not met"));
    assert_eq!(second["state"]["balances"]["actor.resource.face_points"], 0);
    assert_eq!(second["state"]["balances"]["actor.resource.brawn"], 2);

    let full = rehearse(
        &rules,
        serde_json::from_value(json!({"seed": 1, "commands": [
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.raise_full"}
        ]}))
        .unwrap(),
    )
    .unwrap();
    let refused = &full["receipts"][0];
    assert_eq!(refused["accepted"], false);
    assert!(refused["reason"]
        .as_str()
        .unwrap_or("")
        .contains("a face may hold at most 1 points"));
    assert_eq!(
        refused["state"]["balances"]["actor.resource.face_points"],
        1
    );
    assert_eq!(refused["state"]["balances"]["actor.resource.brawn"], 1);
    assert!(refused["state"].get("faces").is_none());

    let mut branched = body.clone();
    branched["procedures"][0]["steps"] = json!([{
        "op": "branch",
        "when": {"lit": true, "type": "boolean"},
        "then": [{"op": "face", "resource": "brawn", "die": "iron", "index": 0, "attribute": "Brawn"}],
    }]);
    let imported = import_checks(&profile(branched)).expect("branched face");
    assert_eq!(imported["scope"], json!("procedure_document"));
}

#[test]
fn a_roll_replaces_the_pool_and_a_blank_face_adds_nothing() {
    let body = json!({
        "version": 1,
        "revision": "m2-open-pool",
        "dice": [{
            "id": "iron",
            "cap": 1,
            "faces": [{"Brawn": 1}, {}, {"Finesse": 1}, {"Insight": 1}]
        }],
        "procedures": [{
            "id": "open_pool",
            "label": "Open the pool",
            "player_action": true,
            "actor": "self",
            "inputs": [],
            "outputs": [],
            "steps": [{"op": "pool"}]
        }]
    });
    let imported = draft(body.clone());
    assert_eq!(
        imported["rules"]["procedures"][0]["steps"][0]["effect"],
        json!({"op": "pool"})
    );
    let rules = serde_json::from_value(imported).unwrap();
    let opened = rehearse(
        &rules,
        serde_json::from_value(json!({"seed": 1, "commands": [
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.open_pool", "positions": [1]},
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.open_pool", "positions": [2]}
        ]}))
        .unwrap(),
    )
    .unwrap();
    let first = &opened["receipts"][0];
    assert_eq!(first["accepted"], true);
    assert_eq!(first["state"]["pools"]["actor"], json!({"Brawn": 1}));
    let second = &opened["receipts"][1];
    assert_eq!(second["accepted"], true);
    assert_eq!(second["state"]["pools"]["actor"], json!({}));

    let mut branched = body.clone();
    branched["procedures"][0]["steps"] = json!([{
        "op": "branch",
        "when": {"lit": true, "type": "boolean"},
        "then": [{"op": "pool"}],
    }]);
    let imported = import_checks(&profile(branched)).expect("branched pool");
    assert_eq!(imported["scope"], json!("procedure_document"));
}

fn ability_check(modifier: i64) -> Value {
    json!({
        "version": 1,
        "revision": "m2-ember-check",
        "resources": [
            {"id": "modifier", "label": "Modifier", "min": -5, "max": 20, "initial": modifier, "owner": "personal"},
            {"id": "mark", "label": "Mark", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99, "initial": 10, "owner": "personal"}
        ],
        "values": [{"id": "target", "label": "Difficulty", "type": "number", "initial": 12}],
        "procedures": [{
            "id": "check",
            "label": "Ability check",
            "player_action": true,
            "actor": "self",
            "inputs": [],
            "outputs": [
                {"name": "total", "type": "number"},
                {"name": "success", "type": "boolean"},
                {"name": "mark", "type": "number"}
            ],
            "steps": [
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
                {"op": "set", "name": "total", "type": "number", "value": {
                    "calc": "add", "of": [
                        {"read": "die", "reading": "sum"},
                        {"ref": "resource.modifier"}
                    ]
                }},
                {"op": "compare", "as": "margin", "left": {"ref": "total"}, "right": {"ref": "value.target"}},
                {"op": "set", "name": "success", "type": "boolean", "value": {
                    "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}]
                }},
                {"op": "branch", "when": {"ref": "success"}, "then": [
                    {"op": "adjust", "resource": "mark", "amount": {"lit": 1}}
                ]},
                {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
                {"op": "commit"}
            ]
        }]
    })
}

fn play_check(modifier: i64, position: usize) -> Value {
    let imported = draft(ability_check(modifier));
    let steps = &imported["rules"]["procedures"][0]["steps"];
    assert_eq!(steps[0]["op"], "sum");
    assert_eq!(steps[1]["op"], "add");
    assert_eq!(steps[1]["right"]["read"], "actor.resource.modifier");
    assert_eq!(steps[2]["op"], "margin");
    assert_eq!(steps[2]["right"]["read"], "settings.value.target");
    assert_eq!(steps[3]["op"], "pass");
    assert_eq!(steps[4]["op"], "when");
    assert_eq!(
        steps[4]["pass"],
        json!([{"op": "adjust", "account": "actor.resource.mark", "delta": {"literal": 1}}])
    );
    assert_eq!(steps[4]["fail"], json!([]));
    assert_eq!(steps[5]["op"], "remember");
    let rules = serde_json::from_value(imported).unwrap();
    let case = json!({
        "seed": 1,
        "commands": [{
            "kind": "play",
            "seat": "actor.seat.player",
            "action": "actor.action.check",
            "positions": [position]
        }]
    });
    rehearse(&rules, serde_json::from_value(case).unwrap()).unwrap()["receipts"][0].clone()
}

fn osr_save() -> Value {
    json!({
        "version": 1,
        "revision": "m2-osr-save",
        "resources": [
            {"id": "mark", "label": "Mark", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
            {"id": "hp", "label": "Hit points", "min": 0, "max": 99, "initial": 10, "owner": "personal"}
        ],
        "values": [{"id": "target", "label": "Save", "type": "number", "initial": 12}],
        "procedures": [{
            "id": "save",
            "label": "Save throw",
            "player_action": true,
            "actor": "self",
            "inputs": [],
            "outputs": [
                {"name": "total", "type": "number"},
                {"name": "success", "type": "boolean"},
                {"name": "mark", "type": "number"}
            ],
            "steps": [
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
                {"op": "set", "name": "total", "type": "number", "value": {
                    "read": "die", "reading": "sum"
                }},
                {"op": "compare", "as": "margin", "left": {"ref": "total"}, "right": {"ref": "value.target"}},
                {"op": "set", "name": "success", "type": "boolean", "value": {
                    "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}]
                }},
                {"op": "branch", "when": {"ref": "success"}, "then": [
                    {"op": "adjust", "resource": "mark", "amount": {"lit": 1}}
                ]},
                {"op": "set", "name": "mark", "type": "number", "value": {"ref": "resource.mark"}},
                {"op": "commit"}
            ]
        }]
    })
}

fn play_save(position: usize) -> Value {
    let imported = draft(osr_save());
    let steps = &imported["rules"]["procedures"][0]["steps"];
    assert_eq!(steps[0]["op"], "sum");
    assert_eq!(steps[1]["op"], "add");
    assert_eq!(steps[1]["right"], json!({"literal": 0}));
    assert_eq!(steps[2]["op"], "margin");
    assert_eq!(steps[2]["right"]["read"], "settings.value.target");
    assert_eq!(steps[3]["op"], "pass");
    assert_eq!(steps[4]["op"], "when");
    assert_eq!(
        steps[4]["pass"],
        json!([{"op": "adjust", "account": "actor.resource.mark", "delta": {"literal": 1}}])
    );
    assert_eq!(steps[4]["fail"], json!([]));
    let rules = serde_json::from_value(imported).unwrap();
    let case = json!({
        "seed": 1,
        "commands": [{
            "kind": "play",
            "seat": "actor.seat.player",
            "action": "actor.action.save",
            "positions": [position]
        }]
    });
    rehearse(&rules, serde_json::from_value(case).unwrap()).unwrap()["receipts"][0].clone()
}

#[test]
fn a_natural_save_ties_and_one_under_leaves_the_mark() {
    // Face 11 is one under 12. The mark and the hit points stay.
    let missed = play_save(11);
    assert_eq!(missed["accepted"], true, "{missed}");
    assert_eq!(missed["captures"]["die"]["faces"], json!([11]));
    assert_eq!(
        missed["captures"]["total"],
        json!({"die": 11, "bonus": 0, "total": 11})
    );
    assert_eq!(missed["captures"]["margin"]["margin"], json!(-1));
    assert_eq!(missed["outputs"]["success"], false);
    assert_eq!(missed["state"]["balances"]["actor.resource.mark"], 0);
    assert_eq!(missed["state"]["balances"]["actor.resource.hp"], 10);

    // Face 12 meets the target. A higher face also marks the pass.
    let tied = play_save(12);
    assert_eq!(tied["accepted"], true, "{tied}");
    assert_eq!(tied["captures"]["total"]["total"], json!(12));
    assert_eq!(tied["captures"]["margin"]["margin"], json!(0));
    assert_eq!(tied["outputs"]["success"], true);
    assert_eq!(tied["state"]["balances"]["actor.resource.mark"], 1);
    assert_eq!(tied["state"]["balances"]["actor.resource.hp"], 10);

    let hit = play_save(13);
    assert_eq!(hit["accepted"], true, "{hit}");
    assert_eq!(hit["captures"]["total"]["total"], json!(13));
    assert_eq!(hit["outputs"]["success"], true);
    assert_eq!(hit["state"]["balances"]["actor.resource.mark"], 1);
    assert_eq!(hit["state"]["balances"]["actor.resource.hp"], 10);
    assert_ne!(missed["outputs"]["success"], tied["outputs"]["success"]);
}

#[test]
fn a_check_adds_the_modifier_and_one_under_leaves_the_mark() {
    // Face 11 plus nothing is one under 12. The mark and the hit points stay.
    let missed = play_check(0, 11);
    assert_eq!(missed["accepted"], true, "{missed}");
    assert_eq!(missed["captures"]["die"]["faces"], json!([11]));
    assert_eq!(
        missed["captures"]["total"],
        json!({"die": 11, "bonus": 0, "total": 11})
    );
    assert_eq!(missed["captures"]["margin"]["margin"], json!(-1));
    assert_eq!(missed["outputs"]["success"], false);
    assert_eq!(missed["state"]["balances"]["actor.resource.mark"], 0);
    assert_eq!(missed["state"]["balances"]["actor.resource.modifier"], 0);
    assert_eq!(missed["state"]["balances"]["actor.resource.hp"], 10);

    // The same face plus one is a tie, and plus two is over. Both mark the pass.
    let tied = play_check(1, 11);
    assert_eq!(tied["accepted"], true, "{tied}");
    assert_eq!(tied["captures"]["total"]["total"], json!(12));
    assert_eq!(tied["captures"]["margin"]["margin"], json!(0));
    assert_eq!(tied["outputs"]["success"], true);
    assert_eq!(tied["state"]["balances"]["actor.resource.mark"], 1);
    assert_eq!(tied["state"]["balances"]["actor.resource.modifier"], 1);
    assert_eq!(tied["state"]["balances"]["actor.resource.hp"], 10);

    let hit = play_check(2, 11);
    assert_eq!(hit["accepted"], true, "{hit}");
    assert_eq!(hit["captures"]["total"]["total"], json!(13));
    assert_eq!(hit["outputs"]["success"], true);
    assert_eq!(hit["state"]["balances"]["actor.resource.mark"], 1);
    assert_eq!(hit["state"]["balances"]["actor.resource.hp"], 10);
    assert_ne!(missed["outputs"]["success"], tied["outputs"]["success"]);
}

#[test]
fn a_reaction_meets_the_standing_face_and_a_short_pool_spends_nothing() {
    let body = json!({
        "version": 1,
        "revision": "m2-react",
        "dice": [{
            "id": "iron",
            "cap": 1,
            "faces": [{}, {}, {}, {}]
        }],
        "pools": {"Brawn": 1},
        "blows": [{"id": "incoming", "face": 1, "ac": 1, "to_hit": 0}],
        "procedures": [
            {
                "id": "react",
                "label": "React",
                "player_action": true,
                "actor": "self",
                "inputs": [],
                "outputs": [],
                "steps": [{"op": "react", "blow": "incoming", "attribute": "Brawn", "cost": 1, "defence": 2}]
            },
            {
                "id": "react_short",
                "label": "React short",
                "player_action": true,
                "actor": "self",
                "inputs": [],
                "outputs": [],
                "steps": [{"op": "react", "blow": "incoming", "attribute": "Brawn", "cost": 2, "defence": 2}]
            },
            {
                "id": "react_idle",
                "label": "React with nothing incoming",
                "player_action": true,
                "actor": "self",
                "inputs": [],
                "outputs": [],
                "steps": [{"op": "react", "blow": "quiet", "attribute": "Brawn", "cost": 1, "defence": 2}]
            }
        ]
    });
    let imported = draft(body.clone());
    assert_eq!(
        imported["rules"]["procedures"][0]["steps"][0]["effect"],
        json!({"op": "react", "blow": "incoming", "attribute": "Brawn", "cost": 1, "defence": 2})
    );
    let rules = serde_json::from_value(imported).unwrap();
    let opened = rehearse(
        &rules,
        serde_json::from_value(json!({
            "seed": 1,
            "pools": {"actor": {"Brawn": 1}},
            "blows": {"actor": {"incoming": {
                "face": 1, "ac": 1, "to_hit": 0, "defence": 0, "would_hit": true
            }}},
            "commands": [
                {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.react_short"},
                {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.react_idle"},
                {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.react", "positions": [1]}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    let short = &opened["receipts"][0];
    assert_eq!(short["accepted"], false);
    assert!(short["reason"]
        .as_str()
        .unwrap_or("")
        .contains("don't cover"));
    assert_eq!(short["state"]["pools"]["actor"]["Brawn"], 1);
    assert_eq!(short["state"]["blows"]["actor"]["incoming"]["face"], 1);
    assert_eq!(
        short["state"]["blows"]["actor"]["incoming"]["would_hit"],
        true
    );
    let idle = &opened["receipts"][1];
    assert_eq!(idle["accepted"], false);
    assert!(idle["reason"]
        .as_str()
        .unwrap_or("")
        .contains("no incoming attack"));
    assert_eq!(idle["state"]["pools"]["actor"]["Brawn"], 1);
    assert_eq!(idle["state"]["blows"]["actor"]["incoming"]["face"], 1);
    assert_eq!(
        idle["state"]["blows"]["actor"]["incoming"]["would_hit"],
        true
    );
    let met = &opened["receipts"][2];
    assert_eq!(met["accepted"], true);
    assert!(met["state"]["pools"]["actor"].get("Brawn").is_none());
    assert_eq!(met["state"]["blows"]["actor"]["incoming"]["face"], 1);
    assert_eq!(met["state"]["blows"]["actor"]["incoming"]["defence"], 2);
    assert_eq!(
        met["state"]["blows"]["actor"]["incoming"]["would_hit"],
        false
    );

    let mut branched = body.clone();
    branched["procedures"][0]["steps"] = json!([{
        "op": "branch",
        "when": {"lit": true, "type": "boolean"},
        "then": [{"op": "react", "blow": "incoming", "attribute": "Brawn", "cost": 1, "defence": 2}],
    }]);
    let imported = import_checks(&profile(branched)).expect("branched react");
    assert_eq!(imported["scope"], json!("procedure_document"));
}

#[test]
fn a_strike_spends_one_point_and_a_natural_twenty_is_not_doubled() {
    let body = json!({
        "version": 1,
        "revision": "m2-strike",
        "pool": {"Brawn": 1},
        "procedures": [{
            "id": "strike",
            "label": "Strike",
            "player_action": true,
            "actor": "self",
            "inputs": [],
            "outputs": [],
            "steps": [{"op": "strike", "attribute": "Brawn", "damage": 1, "ac": 10}]
        }]
    });
    let imported = draft(body.clone());
    assert_eq!(
        imported["rules"]["procedures"][0]["steps"][0]["effect"],
        json!({"op": "strike", "attribute": "Brawn", "damage": 1, "ac": 10})
    );
    let rules = serde_json::from_value(imported).unwrap();
    let missed = rehearse(
        &rules,
        serde_json::from_value(json!({"seed": 7, "pools": {"actor": {"Brawn": 1}}, "commands": [
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.strike", "positions": [1], "target": "bo"},
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.strike", "target": "bo"}
        ]}))
        .unwrap(),
    )
    .unwrap();
    let fumble = &missed["receipts"][0];
    assert_eq!(fumble["accepted"], true);
    assert_eq!(fumble["state"]["pools"]["actor"], json!({}));
    assert!(fumble["state"].get("wounds").is_none());
    let bare = &missed["receipts"][1];
    assert_eq!(bare["accepted"], false);
    assert!(
        bare["reason"]
            .as_str()
            .unwrap_or("")
            .contains("Your dice this round don't cover the Brawn x1 that needs"),
        "{}",
        bare["reason"]
    );
    assert_eq!(bare["state"]["pools"]["actor"], json!({}));
    assert!(bare["state"].get("wounds").is_none());

    let struck = rehearse(
        &rules,
        serde_json::from_value(json!({"seed": 7, "pools": {"actor": {"Brawn": 1}}, "commands": [
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.strike", "positions": [20], "target": "bo"}
        ]}))
        .unwrap(),
    )
    .unwrap();
    let hit = &struck["receipts"][0];
    assert_eq!(hit["accepted"], true);
    assert_eq!(hit["state"]["wounds"]["bo"], 1);
    assert_eq!(hit["state"]["pools"]["actor"], json!({}));

    let refused = rehearse(
        &rules,
        serde_json::from_value(json!({"seed": 7, "pools": {"actor": {"Brawn": 1}}, "commands": [
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.strike", "target": "actor"},
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.strike"}
        ]}))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(refused["receipts"][0]["accepted"], false);
    assert!(refused["receipts"][0]["reason"]
        .as_str()
        .unwrap_or("")
        .contains("Choose another actor"));
    assert_eq!(
        refused["receipts"][0]["state"]["pools"]["actor"]["Brawn"],
        1
    );
    assert_eq!(refused["receipts"][1]["accepted"], false);
    assert!(refused["receipts"][1]["reason"]
        .as_str()
        .unwrap_or("")
        .contains("no target"));
    assert_eq!(
        refused["receipts"][1]["state"]["pools"]["actor"]["Brawn"],
        1
    );

    let mut branched = body.clone();
    branched["procedures"][0]["steps"] = json!([{
        "op": "branch",
        "when": {"lit": true, "type": "boolean"},
        "then": [{"op": "strike", "attribute": "Brawn", "damage": 1, "ac": 10}],
    }]);
    let imported = import_checks(&profile(branched)).expect("branched strike");
    assert_eq!(imported["scope"], json!("procedure_document"));
}

#[test]
fn only_an_explicit_sheet_binding_changes_the_initial_balance_and_digest() {
    let mut body = check(json!([]));
    body["resources"] =
        json!([{"id":"spot","label":"Tide","owner":"personal","min":0,"max":10,"initial":4}]);
    let plain = serde_json::from_value(draft(body.clone())).unwrap();
    body["resources"][0]["sheet"] = json!({"skill":"Tide"});
    let bound = serde_json::from_value(draft(body)).unwrap();
    assert_ne!(compile(&plain).digest, compile(&bound).digest);
    let run = |rules, value| {
        rehearse(
            rules,
            serde_json::from_value(json!({
                "seed":7, "commands":[{"kind":"play","seat":"actor.seat.player","action":"actor.action.check-1","positions":[16]}],
                "sheet_values":{"actor":{"skill":{"Tide":value}},"other":{"skill":{"Tide":9}}}
            }))
            .unwrap(),
        )
    };
    assert_eq!(
        run(&plain, 7).unwrap()["receipts"][0]["state"]["balances"]["actor.resource.spot"],
        4
    );
    assert_eq!(
        run(&bound, 0).unwrap()["receipts"][0]["state"]["balances"]["actor.resource.spot"],
        0
    );
    assert_eq!(
        run(&bound, 7).unwrap()["receipts"][0]["state"]["balances"]["actor.resource.spot"],
        7
    );
    assert!(run(&bound, 11).unwrap_err().contains("outside bounds"));
    assert_eq!(
        run(&bound, 2).unwrap()["receipts"][0]["state"]["balances"]["actor.resource.spot"],
        2,
        "a later sheet value is the rehearsal start"
    );
}

#[test]
fn rehearsal_reads_the_sheet_again_when_execution_is_authored() {
    let body = json!({
        "version": 1,
        "revision": "shoals",
        "resources": [{
            "id": "depth",
            "min": 0,
            "max": 12,
            "initial": 2,
            "owner": "personal",
            "sheet": {"field": "tide"},
            "read": "execution"
        }],
        "procedures": [{
            "id": "sound",
            "label": "Sound",
            "player_action": true,
            "actor": "self",
            "inputs": [],
            "outputs": [],
            "available": {"calc": "gte", "of": [{"ref": "resource.depth"}, {"lit": 1}]},
            "steps": [{"op": "adjust", "resource": "depth", "amount": {"lit": -1}}]
        }]
    });
    let rules = serde_json::from_value(draft(body)).unwrap();
    let play = json!({"kind":"play","seat":"actor.seat.player","action":"actor.action.sound"});
    let played = rehearse(
        &rules,
        serde_json::from_value(json!({
            "seed": 7,
            "commands": [play.clone(), play],
            "sheet_values": {"actor": {"field": {"tide": 4}}}
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(played["receipts"][0]["accepted"], true, "{played}");
    assert_eq!(
        played["receipts"][0]["state"]["balances"]["actor.resource.depth"],
        3
    );
    assert_eq!(played["receipts"][1]["accepted"], true, "{played}");
    assert_eq!(
        played["receipts"][1]["state"]["balances"]["actor.resource.depth"], 3,
        "read-at-execution re-reads the sheet before the next play: {played}"
    );

    let refused = rehearse(
        &rules,
        serde_json::from_value(json!({
            "seed": 7,
            "commands": [play],
            "sheet_values": {"actor": {"field": {"tide": 0}}}
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(refused["receipts"][0]["accepted"], false, "{refused}");
    assert_eq!(
        refused["receipts"][0]["state"]["balances"]["actor.resource.depth"],
        0
    );
}

#[test]
fn a_pending_choice_keeps_an_earlier_execution_sheet_spend() {
    let body = json!({
        "version": 1,
        "revision": "shoals",
        "resources": [{
            "id": "depth",
            "min": 0,
            "max": 12,
            "initial": 2,
            "owner": "personal",
            "sheet": {"field": "tide"},
            "read": "execution"
        }],
        "procedures": [
            {
                "id": "sound",
                "label": "Sound",
                "player_action": true,
                "actor": "self",
                "inputs": [],
                "outputs": [],
                "available": {"calc": "gte", "of": [{"ref": "resource.depth"}, {"lit": 1}]},
                "steps": [{"op": "adjust", "resource": "depth", "amount": {"lit": -1}}]
            },
            {
                "id": "ask",
                "label": "Ask",
                "player_action": true,
                "actor": "self",
                "inputs": [],
                "outputs": [],
                "steps": [{
                    "op": "choice",
                    "as": "answer",
                    "type": "boolean",
                    "prompt": "Keep sounding?",
                    "options": [
                        {"id": "yes", "label": "Yes", "value": true},
                        {"id": "no", "label": "No", "value": false}
                    ]
                }]
            }
        ]
    });
    let rules = serde_json::from_value(draft(body)).unwrap();
    let played = rehearse(
        &rules,
        serde_json::from_value(json!({
            "seed": 7,
            "commands": [
                {"kind":"play","seat":"actor.seat.player","action":"actor.action.sound"},
                {"kind":"play","seat":"actor.seat.player","action":"actor.action.ask"},
                {"kind":"play","seat":"actor.seat.player","action":"actor.action.sound"},
                {"kind":"cancel","seat":"actor.seat.player","ticket": 2},
                {"kind":"play","seat":"actor.seat.player","action":"actor.action.sound"}
            ],
            "sheet_values": {"actor": {"field": {"tide": 4}}}
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(played["receipts"][0]["accepted"], true, "{played}");
    assert_eq!(
        played["receipts"][0]["state"]["balances"]["actor.resource.depth"],
        3
    );
    assert_eq!(played["receipts"][1]["accepted"], true, "{played}");
    assert_eq!(
        played["receipts"][1]["pending"]["prompt"], "Keep sounding?",
        "{played}"
    );
    assert_eq!(
        played["receipts"][1]["state"]["balances"]["actor.resource.depth"], 3,
        "a waiting play must not replace the earlier spend: {played}"
    );
    assert_eq!(played["receipts"][2]["accepted"], false, "{played}");
    assert_eq!(
        played["receipts"][2]["reason"], "Choice pending",
        "{played}"
    );
    assert_eq!(
        played["receipts"][2]["state"]["balances"]["actor.resource.depth"], 3,
        "a refused play while a choice is pending must keep the earlier spend: {played}"
    );
    assert_eq!(
        played["receipts"][3]["state"]["balances"]["actor.resource.depth"], 3,
        "cancel must keep the earlier spend after the refused play: {played}"
    );
    assert_eq!(played["receipts"][4]["accepted"], true, "{played}");
    assert_eq!(
        played["receipts"][4]["state"]["balances"]["actor.resource.depth"], 3,
        "a later successful play still re-reads the sheet: {played}"
    );
}

#[test]
fn paid_roll_uses_only_the_declared_exceptions_and_actor_pool() {
    let mut body = json!({
        "version":1, "revision":"shoals",
        "procedures":[{"id":"wave","label":"Wave","player_action":true,
            "actor":"self","inputs":[],"outputs":[],
            "steps":[{"op":"strike","attribute":"Tide","damage":3,"ac":1,"sides":6,"cost":2}]
        }]
    });
    let run = |body: &Value, face: u64| {
        let rules = serde_json::from_value(draft(body.clone())).unwrap();
        let case = serde_json::from_value(json!({"seed":7,"pools":{"actor":{"Tide":3}},
            "commands":[{"kind":"play","seat":"actor.seat.player","action":"actor.action.wave",
            "positions":[face],"target":"bo"}]}))
        .unwrap();
        rehearse(&rules, case).unwrap()["receipts"][0].clone()
    };
    let first = run(&body, 1);
    assert_eq!(first["state"]["wounds"]["bo"], 3);
    assert_eq!(first["state"]["pools"]["actor"]["Tide"], 1);
    let invalid = run(&body, 7);
    assert_eq!(invalid["accepted"], false);
    assert_eq!(invalid["state"]["pools"]["actor"]["Tide"], 3);
    body["procedures"][0]["steps"][0]["ac"] = json!(7);
    assert!(run(&body, 6)["state"].get("wounds").is_none());
    body["procedures"][0]["steps"][0]["auto_hit"] = json!(2);
    assert_eq!(run(&body, 2)["state"]["wounds"]["bo"], 3);
    for (key, invalid) in [
        ("cost", 0),
        ("sides", 1001),
        ("auto_hit", 7),
        ("auto_miss", 2),
    ] {
        let mut broken = body.clone();
        broken["procedures"][0]["steps"][0][key] = json!(invalid);
        assert!(import_checks(&profile(broken))
            .unwrap_err()
            .contains("/steps/0"));
    }
}

#[test]
fn assigning_a_setting_overwrites_an_existing_balance_on_every_play() {
    let body = json!({
        "version":1, "revision":"shoals",
        "resources":[{"id":"depth","min":0,"max":12,"initial":2,"owner":"personal",
            "sheet":{"skill":"Pilot"}}],
        "values":[{"id":"level","type":"number","initial":3}],
        "procedures":[{"id":"sound","label":"Sound","player_action":true,
            "actor":"self","inputs":[],"outputs":[],
            "available":{"calc":"gte","of":[{"ref":"resource.depth"},{"lit":1}]},
            "steps":[{"op":"adjust","resource":"depth","set":{"ref":"value.level"}}]
        }]
    });
    let source = draft(body);
    let rules = serde_json::from_value(source.clone()).unwrap();
    let host = enedi_core::document::host_plan(&source);
    assert_eq!(host["ok"], true, "{host}");
    let plan = &host["plan"];
    assert_eq!(plan["resources"][0]["owner"], "personal");
    assert_eq!(plan["resources"][0]["sheet"], json!({"skill":"Pilot"}));
    assert_eq!(
        plan["procedures"][0]["available"],
        json!({
        "calc":"gte","of":[{"ref":"resource.actor.depth"},{"lit":1}]})
    );
    assert_eq!(
        plan["procedures"][0]["steps"][0],
        json!({
        "op":"adjust","resource":"actor.depth","set":{"ref":"value.settings.level"}})
    );
    let play = json!({"kind":"play","seat":"actor.seat.player","action":"actor.action.sound"});
    let run = |initial| {
        let case = serde_json::from_value(json!({"seed":7,"commands":[play,play],
          "sheet_values":{"actor":{"skill":{"Pilot":initial}}}}))
        .unwrap();
        rehearse(&rules, case).unwrap()
    };
    let played = run(2);
    for receipt in played["receipts"].as_array().unwrap() {
        assert_eq!(receipt["accepted"], true);
        assert_eq!(receipt["state"]["balances"]["actor.resource.depth"], 3);
    }
    let refused = run(0);
    assert_eq!(refused["receipts"][0]["accepted"], false);
    assert_eq!(
        refused["receipts"][0]["state"]["balances"]["actor.resource.depth"],
        0
    );
    let mut unsupported = source.clone();
    unsupported["rules"]["resources"][0]["sheet"]["source"] = json!("unknown");
    let report = enedi_core::document::host_plan(&unsupported);
    assert_eq!(report["ok"], false);
    assert!(report["plan"].is_null());
    assert!(report["diagnostics"][0]["path"]
        .as_str()
        .unwrap()
        .ends_with("/sheet"));
}

#[test]
fn shared_visibility_and_sheet_policy_import() {
    let body = json!({
        "version": 1,
        "revision": "1",
        "resources": [
            {
                "id": "hope",
                "label": "Hope",
                "min": 0,
                "max": 6,
                "initial": 2,
                "owner": "personal",
                "sheet": {"field": "tide"},
                "visibility": "owner",
                "missing": "required",
                "read": "seed"
            },
            {
                "id": "alarm",
                "label": "Alarm",
                "min": 0,
                "max": 6,
                "initial": 0,
                "owner": "shared",
                "visibility": "public"
            }
        ],
        "presents": {"studio_omitted": ["resources:tide"]},
        "procedures": [{
            "id": "sound",
            "label": "Sound",
            "player_action": true,
            "steps": [{"op": "adjust", "resource": "hope", "amount": {"lit": 1}}]
        }]
    });
    let imported = import_checks(&profile(body)).expect("import");
    let resources = imported["draft"]["rules"]["resources"].as_array().unwrap();
    let hope = resources.iter().find(|row| row["id"] == "hope").unwrap();
    assert_eq!(hope["owner"], "actor");
    assert_eq!(hope["visibility"], "owner");
    assert_eq!(hope["missing"], "required");
    assert_eq!(hope["read"], "seed");
    let alarm = resources.iter().find(|row| row["id"] == "alarm").unwrap();
    assert_eq!(alarm["owner"], "table");
    assert_eq!(alarm["visibility"], "public");
}

#[test]
fn a_shared_resource_publishes_when_other_write_is_false() {
    let body = json!({
        "version": 1,
        "revision": "1",
        "resources": [{
            "id": "alarm",
            "label": "Alarm",
            "min": 0,
            "max": 6,
            "initial": 0,
            "owner": "shared",
            "other_write": false
        }],
        "procedures": [{
            "id": "sound",
            "label": "Sound",
            "steps": [{"op": "adjust", "resource": "alarm", "amount": {"lit": 1}}]
        }]
    });
    let imported = import_checks(&profile(body)).expect("shared resource publishes");
    let alarm = imported["draft"]["rules"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "alarm")
        .unwrap();
    assert_eq!(alarm["owner"], "table");
}

#[test]
fn other_write_without_personal_owner_is_refused() {
    let body = json!({
        "version": 1,
        "resources": [
            {"id": "hope", "label": "Hope", "min": 0, "max": 6, "initial": 2, "other_write": true}
        ],
        "procedures": [{
            "id": "sound",
            "label": "Sound",
            "steps": [{"op": "adjust", "resource": "hope", "amount": {"lit": 1}}]
        }]
    });
    let err = import_checks(&profile(body)).unwrap_err();
    assert!(
        err.contains("declare personal ownership before granting access"),
        "{err}"
    );
}

fn vote_body() -> Value {
    json!({
        "version": 1,
        "revision": "together",
        "tracks": [{"id": "tide", "label": "Tide", "min": 0, "max": 4, "initial": 0}],
        "procedures": [{
            "id": "vote",
            "label": "Vote",
            "player_action": true,
            "steps": [
                {
                    "op": "choice",
                    "as": "votes",
                    "prompt": "Choose at the same time.",
                    "participants": ["ada", "bo"],
                    "options": [
                        {"id": "yes", "label": "Yes"},
                        {"id": "no", "label": "No"}
                    ]
                },
                {"op": "advance", "track": "tide", "amount": {"lit": 1}}
            ]
        }]
    })
}

#[test]
fn procedure_import_keeps_simultaneous_participants() {
    let imported = import_checks(&profile(vote_body())).expect("import");
    let choice = &imported["draft"]["rules"]["procedures"][0]["steps"][0];
    assert_eq!(
        choice["participants"],
        json!(["ada.seat.player", "bo.seat.player"])
    );
    assert_eq!(choice["seat"], "ada.seat.player");
    let seats = imported["draft"]["rules"]["seats"].as_array().unwrap();
    assert!(seats
        .iter()
        .any(|seat| seat["owner"] == "ada" && seat["id"] == "player"));
    assert!(seats
        .iter()
        .any(|seat| seat["owner"] == "bo" && seat["id"] == "player"));

    let rules = serde_json::from_value(imported["draft"].clone()).unwrap();
    let play = |commands: Value| {
        rehearse(
            &rules,
            serde_json::from_value(json!({"seed": 1, "commands": commands})).unwrap(),
        )
        .unwrap()
    };
    let waiting = play(json!([
        {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.vote"}
    ]));
    assert_eq!(
        waiting["receipts"][0]["pending"]["participants"],
        json!(["ada.seat.player", "bo.seat.player"])
    );
    assert_eq!(
        waiting["receipts"][0]["state"]["balances"]["actor.track.tide"],
        0
    );
    let finished = play(json!([
        {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.vote"},
        {"kind": "answer", "seat": "bo.seat.player", "ticket": 1, "option": "yes"},
        {"kind": "answer", "seat": "ada.seat.player", "ticket": 1, "option": "no"}
    ]));
    assert_eq!(finished["receipts"][2]["accepted"], true, "{finished}");
    assert_eq!(
        finished["receipts"][2]["state"]["balances"]["actor.track.tide"],
        1
    );

    let mut one = vote_body();
    one["procedures"][0]["steps"][0]["participants"] = json!(["ada"]);
    let err = import_checks(&profile(one)).unwrap_err();
    assert!(err.contains("at least two seats"), "{err}");
}

#[test]
fn the_host_lowers_a_rehearsal_choice_including_simultaneous_seats() {
    let imported = import_checks(&profile(vote_body())).expect("import");
    let host = enedi_core::document::host_plan(&imported["draft"]);
    assert_eq!(host["ok"], true, "{host}");
    let step = &host["plan"]["procedures"][0]["steps"][0];
    assert_eq!(step["op"], "choice");
    assert_eq!(step["participants"], json!(["ada", "bo"]));
    assert_eq!(
        host["plan"]["procedures"][0]["steps"][1],
        json!({"op": "advance", "track": "actor.tide", "amount": {"lit": 1}})
    );

    let session = json!({
        "document": host["plan"],
        "values": {"[\"track\", \"actor.tide\"]": 0}
    })
    .to_string();
    let opened: Value = serde_json::from_str(
        &enedi_core::executor::start(&session, "vote", "{}", "ada", "[]", false).unwrap(),
    )
    .unwrap();
    assert_eq!(opened["status"], "waiting_choice");
    assert_eq!(opened["waiting"]["participants"], json!(["ada", "bo"]));
    assert_eq!(opened["values"]["[\"track\", \"actor.tide\"]"], 0);
    let first: Value = serde_json::from_str(
        &enedi_core::executor::resume(
            &opened["session"].to_string(),
            &json!({"option": "yes", "actor": "bo"}).to_string(),
            false,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(first["status"], "waiting_choice");
    assert_eq!(first["values"]["[\"track\", \"actor.tide\"]"], 0);
    let done: Value = serde_json::from_str(
        &enedi_core::executor::resume(
            &first["session"].to_string(),
            &json!({"option": "no", "actor": "ada"}).to_string(),
            false,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["values"]["[\"track\", \"actor.tide\"]"], 1);

    let single = check(json!([
        {"op":"choice","as":"answer_1","type":"boolean","prompt":"Accept or refuse?",
         "options":[{"id":"accept","label":"Accept","value":true},{"id":"refuse","label":"Refuse","value":false}]},
        {"op":"branch","when":{"ref":"answer_1"},
         "then":[{"op":"adjust","resource":"hope","amount":{"lit":1}}],
         "else":[{"op":"adjust","resource":"hope","amount":{"lit":-1}}]}
    ]));
    let mut single = single;
    single["resources"] =
        json!([{"id":"hope","label":"Hope","min":0,"max":6,"initial":1,"owner":"personal"}]);
    let imported = import_checks(&profile(single)).expect("single-seat import");
    let host = enedi_core::document::host_plan(&imported["draft"]);
    assert_eq!(host["ok"], true, "{host}");
    let steps = host["plan"]["procedures"][0]["steps"].as_array().unwrap();
    assert!(steps.iter().any(|step| step["op"] == "choice"));
    assert!(steps.iter().any(|step| {
        step["op"] == "branch" && step["when"]["calc"] == "eq" && step["then"][0]["op"] == "adjust"
    }));
    let session = json!({
        "document": host["plan"],
        "values": {"[\"resource\", \"actor.hope\"]": 1}
    })
    .to_string();
    let opened: Value = serde_json::from_str(
        &enedi_core::executor::start(&session, "check-1", "{}", "actor", "[]", false).unwrap(),
    )
    .unwrap();
    assert_eq!(opened["status"], "waiting_choice", "{opened}");
    let accepted: Value = serde_json::from_str(
        &enedi_core::executor::resume(
            &opened["session"].to_string(),
            &json!({"option": "accept", "actor": "actor"}).to_string(),
            false,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(accepted["status"], "completed", "{accepted}");
    assert_eq!(accepted["values"]["[\"actor\", \"actor.hope\"]"], 2);
    assert_eq!(accepted["mutations"][0]["committed"], true, "{accepted}");
}

fn window_body(window: &str) -> Value {
    let wait = json!({
        "op": "wait",
        "kind": window,
        "procedure": "brace",
        "optional": true,
        "prompt": if window == "after" {
            "Play after this step or pass."
        } else {
            "Play before this step or pass."
        }
    });
    let tide = json!({"op": "advance", "track": "tide", "amount": {"lit": 1}});
    let steps = if window == "after" {
        json!([tide, wait])
    } else {
        json!([wait, tide])
    };
    json!({
        "version": 1,
        "revision": "timing",
        "resources": [{"id": "oil", "label": "Oil", "min": 0, "max": 9, "initial": 2, "owner": "personal"}],
        "tracks": [
            {"id": "light", "label": "Light", "min": 0, "max": 6, "initial": 1},
            {"id": "tide", "label": "Tide", "min": 0, "max": 4, "initial": 0}
        ],
        "procedures": [
            {
                "id": "brace",
                "label": "Brace",
                "player_action": false,
                "cost": [{"resource": "oil", "amount": 1}],
                "steps": [{"op": "advance", "track": "light", "amount": {"lit": 1}}]
            },
            {
                "id": "search",
                "label": "Search",
                "player_action": true,
                "steps": steps
            }
        ]
    })
}

#[test]
fn procedure_import_keeps_before_and_after_windows() {
    for window in ["before", "after"] {
        let imported = import_checks(&profile(window_body(window))).expect("import");
        let search = imported["draft"]["rules"]["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "search")
            .unwrap();
        let invoke = search["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["op"] == "invoke")
            .unwrap();
        assert_eq!(invoke["window"], window);
        assert_eq!(
            invoke["ability"],
            format!("actor.template.brace-{window}.ability.brace")
        );
        let ability = &imported["draft"]["rules"]["templates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == format!("brace-{window}"))
            .unwrap()["abilities"][0];
        assert_eq!(ability["window"], window);
        assert_eq!(ability["costs"][0]["account"], "actor.resource.oil");

        let rules = serde_json::from_value(imported["draft"].clone()).unwrap();
        let play = |commands: Value| {
            rehearse(
                &rules,
                serde_json::from_value(json!({"seed": 1, "commands": commands})).unwrap(),
            )
            .unwrap()
        };
        let waiting = play(json!([
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.search"}
        ]));
        let pending = &waiting["receipts"][0]["pending"];
        assert_eq!(pending["window"], window, "{waiting}");
        assert_eq!(
            pending["prompt"],
            if window == "after" {
                "Play after this step or pass."
            } else {
                "Play before this step or pass."
            }
        );
        assert_eq!(
            waiting["receipts"][0]["state"]["balances"]["actor.resource.oil"],
            2
        );
        assert_eq!(
            waiting["receipts"][0]["state"]["balances"]["actor.track.light"],
            1
        );
        let refused = play(json!([
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.search"},
            {"kind": "answer", "seat": "bo.seat.player", "ticket": 1, "option": "play"}
        ]));
        assert_eq!(refused["receipts"][1]["accepted"], false);
        assert_eq!(
            refused["receipts"][1]["state"]["balances"]["actor.resource.oil"],
            2
        );
        assert_eq!(
            refused["receipts"][1]["state"]["balances"]["actor.track.tide"],
            waiting["receipts"][0]["state"]["balances"]["actor.track.tide"]
        );

        let passed = play(json!([
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.search"},
            {"kind": "answer", "seat": "actor.seat.player", "ticket": 1, "option": "pass"}
        ]));
        assert_eq!(passed["receipts"][1]["accepted"], true, "{passed}");
        assert_eq!(
            passed["receipts"][1]["state"]["balances"]["actor.resource.oil"],
            2
        );
        assert_eq!(
            passed["receipts"][1]["state"]["balances"]["actor.track.light"],
            1
        );
        assert_eq!(
            passed["receipts"][1]["state"]["balances"]["actor.track.tide"],
            1
        );

        let played = play(json!([
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.search"},
            {"kind": "answer", "seat": "actor.seat.player", "ticket": 1, "option": "play"}
        ]));
        assert_eq!(played["receipts"][1]["accepted"], true, "{played}");
        assert_eq!(
            played["receipts"][1]["state"]["balances"]["actor.resource.oil"],
            1
        );
        assert_eq!(
            played["receipts"][1]["state"]["balances"]["actor.track.light"],
            2
        );
        assert_eq!(
            played["receipts"][1]["state"]["balances"]["actor.track.tide"],
            1
        );
    }

    let mut missing = window_body("before");
    missing["procedures"][1]["steps"][0]["procedure"] = json!("");
    let err = import_checks(&profile(missing)).unwrap_err();
    assert!(err.contains("procedure"), "{err}");

    let mut rolled = window_body("before");
    rolled["procedures"][0]["steps"] = json!([
        {"op":"roll","as":"roll","count":{"lit":1},"sides":6,"against":{"lit":4},"source":"Character"},
        {"op":"set","name":"success","type":"boolean","value":{"calc":"gte","of":[{"read":"roll","reading":"margin"},{"lit":0}]}}
    ]);
    rolled["procedures"][0]["outputs"] = json!([{"name":"success","type":"boolean"}]);
    let imported = import_checks(&profile(rolled)).expect("rolled helper");
    let ability = &imported["draft"]["rules"]["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "brace-before")
        .unwrap()["abilities"][0];
    assert_eq!(ability["effects"][0]["procedure"], "actor.procedure.brace");
    let rules = serde_json::from_value(imported["draft"].clone()).unwrap();
    let played = rehearse(
        &rules,
        serde_json::from_value(json!({
            "seed": 1,
            "commands": [
                {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.search", "positions": [6]},
                {"kind": "answer", "seat": "actor.seat.player", "ticket": 1, "option": "play"}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(played["receipts"][1]["accepted"], true, "{played}");
    assert_eq!(
        played["receipts"][1]["state"]["balances"]["actor.track.tide"],
        1
    );
    assert_eq!(played["receipts"][1]["captures"]["roll"]["faces"][0], 6);
}

#[test]
fn procedure_import_plays_a_window_helper_that_chooses() {
    let mut body = window_body("before");
    body["procedures"][0]["steps"] = json!([{
        "op": "choice",
        "as": "pick",
        "prompt": "Raise the light?",
        "options": [
            {"id": "yes", "label": "Yes", "effects": [{"op": "advance", "track": "light", "amount": {"lit": 1}}]},
            {"id": "no", "label": "No"}
        ]
    }]);
    let imported = import_checks(&profile(body)).expect("choice helper");
    let rules = serde_json::from_value(imported["draft"].clone()).unwrap();
    let play = |commands: Value| {
        rehearse(
            &rules,
            serde_json::from_value(json!({"seed": 1, "commands": commands})).unwrap(),
        )
        .unwrap()
    };
    let waiting = play(json!([
        {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.search"}
    ]));
    assert_eq!(waiting["receipts"][0]["pending"]["window"], "before");
    let choosing = play(json!([
        {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.search"},
        {"kind": "answer", "seat": "actor.seat.player", "ticket": 1, "option": "play"}
    ]));
    assert_eq!(
        choosing["receipts"][1]["pending"]["prompt"], "Raise the light?",
        "{choosing}"
    );
    assert_eq!(
        choosing["receipts"][1]["state"]["balances"]["actor.track.tide"],
        0
    );
    let refused = play(json!([
        {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.search"},
        {"kind": "answer", "seat": "actor.seat.player", "ticket": 1, "option": "play"},
        {"kind": "answer", "seat": "bo.seat.player", "ticket": 2, "option": "yes"}
    ]));
    assert_eq!(refused["receipts"][2]["accepted"], false);
    assert_eq!(
        refused["receipts"][2]["state"]["balances"]["actor.track.light"],
        1
    );
    let done = play(json!([
        {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.search"},
        {"kind": "answer", "seat": "actor.seat.player", "ticket": 1, "option": "play"},
        {"kind": "answer", "seat": "actor.seat.player", "ticket": 2, "option": "yes"}
    ]));
    assert_eq!(done["receipts"][2]["accepted"], true, "{done}");
    assert_eq!(
        done["receipts"][2]["state"]["balances"]["actor.track.light"],
        2
    );
    assert_eq!(
        done["receipts"][2]["state"]["balances"]["actor.track.tide"],
        1
    );
}

#[test]
fn procedure_import_keeps_a_reaction_wait() {
    let mut body = window_body("before");
    body["procedures"][1]["steps"][0] = json!({
        "op": "wait",
        "kind": "reaction",
        "procedure": "brace",
        "optional": true,
        "prompt": "Play a reaction or pass."
    });
    let imported = import_checks(&profile(body.clone())).expect("reaction");
    let search = imported["draft"]["rules"]["procedures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "search")
        .unwrap();
    let invoke = search["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["op"] == "invoke")
        .unwrap();
    assert_eq!(invoke["window"], "reaction");
    assert_eq!(invoke["optional"], true);
    let rules = serde_json::from_value(imported["draft"].clone()).unwrap();
    let waiting = rehearse(
        &rules,
        serde_json::from_value(json!({
            "seed": 1,
            "commands": [{"kind": "play", "seat": "actor.seat.player", "action": "actor.action.search"}]
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(waiting["receipts"][0]["pending"]["window"], "reaction");
    assert_eq!(
        waiting["receipts"][0]["pending"]["prompt"],
        "Play a reaction or pass."
    );
    let passed = rehearse(
        &rules,
        serde_json::from_value(json!({
            "seed": 1,
            "commands": [
                {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.search"},
                {"kind": "answer", "seat": "actor.seat.player", "ticket": 1, "option": "pass"}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(passed["receipts"][1]["accepted"], true, "{passed}");
    assert_eq!(
        passed["receipts"][1]["state"]["balances"]["actor.track.tide"],
        1
    );
    assert_eq!(
        passed["receipts"][1]["state"]["balances"]["actor.resource.oil"],
        2
    );

    body["procedures"][1]["steps"][0]["optional"] = json!(false);
    let required = import_checks(&profile(body)).expect("required reaction");
    let rules = serde_json::from_value(required["draft"].clone()).unwrap();
    let blocked = rehearse(
        &rules,
        serde_json::from_value(json!({
            "seed": 1,
            "commands": [
                {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.search"},
                {"kind": "answer", "seat": "actor.seat.player", "ticket": 1, "option": "pass"}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(blocked["receipts"][1]["accepted"], false, "{blocked}");
    assert_eq!(
        blocked["receipts"][1]["pending"]["prompt"],
        "Play a reaction."
    );
    assert_eq!(
        blocked["receipts"][1]["state"]["balances"]["actor.track.tide"],
        0
    );
    let played = rehearse(
        &rules,
        serde_json::from_value(json!({
            "seed": 1,
            "commands": [
                {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.search"},
                {"kind": "answer", "seat": "actor.seat.player", "ticket": 1, "option": "play"}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(played["receipts"][1]["accepted"], true, "{played}");
    assert_eq!(
        played["receipts"][1]["state"]["balances"]["actor.resource.oil"],
        1
    );
    assert_eq!(
        played["receipts"][1]["state"]["balances"]["actor.track.light"],
        2
    );
}

#[test]
fn the_host_lowers_a_rehearsal_window() {
    for window in ["before", "after"] {
        let imported = import_checks(&profile(window_body(window))).expect("import");
        let host = enedi_core::document::host_plan(&imported["draft"]);
        assert_eq!(host["ok"], true, "{host}");
        let search = host["plan"]["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "search")
            .unwrap();
        let wait = search["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["op"] == "wait")
            .unwrap();
        assert_eq!(wait["kind"], window);
        assert_eq!(wait["procedure"], "brace");
        assert_eq!(wait["optional"], true);

        let session = json!({
            "document": host["plan"],
            "values": {
                "[\"actor\", \"actor.oil\"]": 2,
                "[\"track\", \"actor.light\"]": 1,
                "[\"track\", \"actor.tide\"]": 0
            }
        })
        .to_string();
        let opened: Value = serde_json::from_str(
            &enedi_core::executor::start(&session, "search", "{}", "ada", "[]", false).unwrap(),
        )
        .unwrap();
        assert_eq!(opened["status"], "waiting_reaction", "{opened}");
        assert_eq!(opened["waiting"]["window"], window);
        assert_eq!(opened["waiting"]["procedure"], "brace");
        let passed: Value = serde_json::from_str(
            &enedi_core::executor::resume(
                &opened["session"].to_string(),
                &json!({"option": "pass", "actor": "ada"}).to_string(),
                false,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(passed["status"], "completed", "{passed}");
        assert_eq!(passed["values"]["[\"track\", \"actor.tide\"]"], 1);
        assert_eq!(passed["values"]["[\"track\", \"actor.light\"]"], 1);

        let opened: Value = serde_json::from_str(
            &enedi_core::executor::start(&session, "search", "{}", "ada", "[]", false).unwrap(),
        )
        .unwrap();
        let played: Value = serde_json::from_str(
            &enedi_core::executor::resume(
                &opened["session"].to_string(),
                &json!({"option": "play", "actor": "ada"}).to_string(),
                false,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(played["status"], "completed", "{played}");
        assert_eq!(played["values"]["[\"track\", \"actor.tide\"]"], 1);
        assert_eq!(played["values"]["[\"track\", \"actor.light\"]"], 2);
    }

    let native = json!({
        "format": "authoring_v2",
        "presentation": {"title": "Window", "labels": {}, "advice": [], "panels": []},
        "rules": {
            "owners": [{"id": "actor", "scope": "character"}],
            "fields": [],
            "facts": [],
            "tracks": [
                {"id": "light", "owner": "actor", "min": 0, "max": 6, "initial": 1},
                {"id": "tide", "owner": "actor", "min": 0, "max": 4, "initial": 0}
            ],
            "resources": [{"id": "oil", "owner": "actor", "min": 0, "max": 9, "initial": 2}],
            "dice": [],
            "zones": [],
            "decks": [],
            "object_types": [{"id": "window", "owner": "actor", "fields": []}],
            "templates": [{
                "id": "brace-before",
                "owner": "actor",
                "object_type": "actor.type.window",
                "abilities": [{
                    "id": "brace",
                    "window": "before",
                    "costs": [{"account": "actor.resource.oil", "amount": {"literal": 1}}],
                    "effects": [{"op": "adjust", "account": "actor.track.light", "delta": {"literal": 1}}]
                }]
            }],
            "places": [],
            "connections": [],
            "climates": [],
            "conditions": [],
            "clocks": [],
            "tables": [],
            "values": [],
            "procedures": [{
                "owner": "actor",
                "id": "search",
                "access": "player",
                "automation_level": "automated",
                "steps": [
                    {"op": "invoke", "ability": "actor.template.brace-before.ability.brace", "window": "before"},
                    {"op": "effect", "effect": {"op": "adjust", "account": "actor.track.tide", "delta": {"literal": 1}}}
                ]
            }],
            "actions": [{
                "id": "search",
                "owner": "actor",
                "procedure": "actor.procedure.search",
                "seat": "actor.seat.player"
            }],
            "seats": [{"id": "player", "owner": "actor", "role": "player"}],
            "book_entries": [],
            "book_links": []
        }
    });
    let host = enedi_core::document::host_plan(&native);
    assert_eq!(host["ok"], true, "{host}");
    let brace = host["plan"]["procedures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "brace")
        .expect("synthesized helper");
    assert_eq!(brace["player_action"], false);
    assert_eq!(brace["cost"][0]["resource"], "actor.oil");
    let session = json!({
        "document": host["plan"],
        "values": {
            "[\"actor\", \"actor.oil\"]": 2,
            "[\"track\", \"actor.light\"]": 1,
            "[\"track\", \"actor.tide\"]": 0
        }
    })
    .to_string();
    let opened: Value = serde_json::from_str(
        &enedi_core::executor::start(&session, "search", "{}", "ada", "[]", false).unwrap(),
    )
    .unwrap();
    assert_eq!(opened["status"], "waiting_reaction", "{opened}");
    let played: Value = serde_json::from_str(
        &enedi_core::executor::resume(
            &opened["session"].to_string(),
            &json!({"option": "play", "actor": "ada"}).to_string(),
            false,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(played["status"], "completed", "{played}");
    assert_eq!(played["values"]["[\"track\", \"actor.light\"]"], 2);
    assert_eq!(played["values"]["[\"track\", \"actor.tide\"]"], 1);
}

#[test]
fn the_host_lowers_a_reaction_wait() {
    let mut body = window_body("before");
    body["procedures"][1]["steps"][0] = json!({
        "op": "wait",
        "kind": "reaction",
        "procedure": "brace",
        "optional": true,
        "prompt": "Play a reaction or pass."
    });
    let imported = import_checks(&profile(body)).expect("import");
    let host = enedi_core::document::host_plan(&imported["draft"]);
    assert_eq!(host["ok"], true, "{host}");
    let search = host["plan"]["procedures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "search")
        .unwrap();
    let wait = search["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["op"] == "wait")
        .unwrap();
    assert_eq!(wait["kind"], "reaction");
    assert_eq!(wait["procedure"], "brace");
    assert_eq!(wait["optional"], true);

    let session = json!({
        "document": host["plan"],
        "values": {
            "[\"actor\", \"actor.oil\"]": 2,
            "[\"track\", \"actor.light\"]": 1,
            "[\"track\", \"actor.tide\"]": 0
        }
    })
    .to_string();
    let opened: Value = serde_json::from_str(
        &enedi_core::executor::start(&session, "search", "{}", "ada", "[]", false).unwrap(),
    )
    .unwrap();
    assert_eq!(opened["status"], "waiting_reaction", "{opened}");
    assert_eq!(opened["waiting"]["procedure"], "brace");
    let passed: Value = serde_json::from_str(
        &enedi_core::executor::resume(
            &opened["session"].to_string(),
            &json!({"option": "pass", "actor": "ada"}).to_string(),
            false,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(passed["status"], "completed", "{passed}");
    assert_eq!(passed["values"]["[\"track\", \"actor.tide\"]"], 1);
    assert_eq!(passed["values"]["[\"track\", \"actor.light\"]"], 1);

    let opened: Value = serde_json::from_str(
        &enedi_core::executor::start(&session, "search", "{}", "ada", "[]", false).unwrap(),
    )
    .unwrap();
    let played: Value = serde_json::from_str(
        &enedi_core::executor::resume(
            &opened["session"].to_string(),
            &json!({"reaction": "brace", "actor": "ada"}).to_string(),
            false,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(played["status"], "completed", "{played}");
    assert_eq!(played["values"]["[\"track\", \"actor.tide\"]"], 1);
    assert_eq!(played["values"]["[\"track\", \"actor.light\"]"], 2);
}

#[test]
fn the_host_lowers_a_window_helper_that_rolls() {
    let mut body = window_body("before");
    body["procedures"][0]["steps"] = json!([
        {"op":"roll","as":"roll","count":{"lit":1},"sides":6,"against":{"lit":4},"source":"Character"},
        {"op":"set","name":"success","type":"boolean","value":{"calc":"gte","of":[{"read":"roll","reading":"margin"},{"lit":0}]}}
    ]);
    body["procedures"][0]["outputs"] = json!([{"name":"success","type":"boolean"}]);
    let imported = import_checks(&profile(body)).expect("import");
    let host = enedi_core::document::host_plan(&imported["draft"]);
    assert_eq!(host["ok"], true, "{host}");
    let brace = host["plan"]["procedures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "brace")
        .unwrap();
    assert!(
        brace["steps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|step| step["op"] == "roll"),
        "{brace}"
    );
}

#[test]
fn a_combined_face_adds_every_attribute_to_the_pool() {
    let body = json!({
        "version": 1,
        "revision": "m2-combined-face",
        "dice": [{
            "id": "iron",
            "cap": 3,
            "faces": [{"Brawn": 2, "Insight": 1}, {"Brawn": 2, "Insight": 1}]
        }],
        "procedures": [{
            "id": "open_pool",
            "label": "Open the pool",
            "player_action": true,
            "actor": "self",
            "inputs": [],
            "outputs": [],
            "steps": [{"op": "pool"}]
        }]
    });
    let imported = draft(body.clone());
    let rules = serde_json::from_value(imported).unwrap();
    let opened = rehearse(
        &rules,
        serde_json::from_value(json!({"seed": 1, "commands": [
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.open_pool", "positions": [1]}
        ]}))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(opened["receipts"][0]["accepted"], true);
    assert_eq!(
        opened["receipts"][0]["state"]["pools"]["actor"],
        json!({"Brawn": 2, "Insight": 1})
    );

    let mut over = body;
    over["dice"][0]["faces"][0] = json!({"Brawn": 2, "Insight": 2});
    let err = import_checks(&profile(over)).unwrap_err();
    assert!(err.contains("at most 3"), "{err}");
}

#[test]
fn import_and_compile_refuse_a_procedure_diagnose_fault() {
    let body = json!({
        "version": 1,
        "revision": "1",
        "procedures": [{
            "id": "search",
            "player_action": true,
            "steps": [
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "pool"},
                {"op": "commit"}
            ]
        }]
    });
    let err = import_checks(&profile(body.clone())).unwrap_err();
    assert!(err.contains("a procedure needs a label"), "{err}");
    let compiled = compile_bundle(&profile(body));
    assert_eq!(compiled["ok"], json!(false), "{compiled}");
    let rows = compiled["diagnostics"].as_array().unwrap();
    let messages: Vec<&str> = rows
        .iter()
        .map(|row| row["message"].as_str().unwrap_or(""))
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.contains("a procedure needs a label")),
        "{messages:?}"
    );
    let paths: Vec<&str> = rows
        .iter()
        .map(|row| row["path"].as_str().unwrap_or(""))
        .collect();
    assert!(
        paths
            .iter()
            .any(|path| *path != "/procedures" && path.contains("label")),
        "{paths:?}"
    );
}

#[test]
fn diagnose_accepts_every_wave3_overlay() {
    for family in [
        "d20", "fifth", "fourth", "osr", "tiny", "icrpg", "gurps", "ore",
    ] {
        let document = enedi_core::wave3::document(family).expect(family);
        let faults = enedi_core::procedure_diagnose::diagnose(&document);
        assert!(faults.is_empty(), "{family}: {faults:?}");
    }
}

#[test]
fn imported_piles_and_cards_reach_the_host_and_rehearsal() {
    let body = json!({
        "version": 1,
        "revision": "m2-piles",
        "zones": [
            {"id": "hand", "initial": ["lantern_notes"], "owner": "personal", "visibility": "owner",
             "opposed_icons": ["scroll", "might"],
             "starts": {"actor": ["lantern_notes"], "mark": ["tangled_mark"]}},
            {"id": "spent", "initial": [], "owner": "personal", "visibility": "owner"}
        ],
        "cards": [
            {"id": "lantern_notes", "label": "Lantern Notes", "icons": {"scroll": 2}},
            {"id": "tangled_mark", "label": "Tangled Mark", "icons": {"might": 1}}
        ],
        "tracks": [
            {"id": "resolve", "label": "Resolve", "min": 0, "max": 3, "initial": 2,
             "owner": "personal", "other_write": true}
        ],
        "procedures": [{
            "id": "interpret",
            "label": "Interpret",
            "player_action": true,
            "target": "other_actor",
            "inputs": [],
            "outputs": [{"name": "ahead", "type": "boolean"}],
            "steps": [
                {"op": "move", "card": "lantern_notes", "from": "hand", "to": "spent"},
                {"op": "compare", "as": "gap",
                 "left": {"ref": "card.lantern_notes", "reading": "icons", "at": {"lit": "scroll"}},
                 "right": {"ref": "aim.zone.hand", "reading": "icons", "at": {"lit": "might"}}},
                {"op": "set", "name": "ahead", "type": "boolean",
                 "value": {"calc": "gt", "of": [{"ref": "gap"}, {"lit": 0}]}},
                {"op": "branch", "when": {"ref": "ahead"},
                 "then": [{"op": "advance", "track": "resolve", "target": "other", "amount": {"lit": -1}}],
                 "else": []}
            ]
        }]
    });
    let imported = draft(body);
    assert_eq!(imported["rules"]["cards"][0]["id"], "lantern_notes");
    assert_eq!(imported["rules"]["cards"][0]["icons"]["scroll"], 2);
    let host = enedi_core::document::host_plan(&imported);
    assert_eq!(host["ok"], true, "{host}");
    let plan = &host["plan"];
    let hand = plan["zones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|zone| zone["id"] == "hand")
        .unwrap();
    assert_eq!(hand["owner"], "personal");
    assert_eq!(hand["starts"]["mark"], json!(["tangled_mark"]));
    assert_eq!(hand["opposed_icons"], json!(["scroll", "might"]));
    assert!(plan["cards"]
        .as_array()
        .unwrap()
        .iter()
        .any(|card| card["id"] == "lantern_notes" && card["icons"]["scroll"] == 2));
    assert_eq!(plan["procedures"][0]["target"], "other_actor");
    assert_eq!(
        plan["procedures"][0]["steps"][0],
        json!({"op":"move","card":"lantern_notes","from":"hand","to":"spent"})
    );

    let rules = serde_json::from_value(imported).unwrap();
    let refused = rehearse(
        &rules,
        serde_json::from_value(json!({"seed": 1, "commands": [
            {"kind": "play", "seat": "actor.seat.player", "action": "actor.action.interpret"}
        ]}))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(refused["receipts"][0]["accepted"], false);
    assert_eq!(refused["receipts"][0]["reason"], "no target");

    let played = rehearse(
        &rules,
        serde_json::from_value(json!({
            "seed": 1,
            "target_view": {
                "actor": "actor",
                "kind": "pc",
                "location": "try",
                "alive": true,
                "present": true,
                "ended": false,
                "scene_actors": [
                    {"id": "actor", "kind": "pc", "alive": true, "location": "try", "hidden": false},
                    {"id": "mark", "kind": "enemy", "alive": true, "location": "try", "hidden": false}
                ]
            },
            "commands": [{
                "kind": "play",
                "seat": "actor.seat.player",
                "action": "actor.action.interpret",
                "target": "mark"
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    let receipt = &played["receipts"][0];
    assert_eq!(receipt["accepted"], true, "{receipt}");
    assert_eq!(receipt["state"]["zones"]["actor.zone.hand"], json!([]));
    assert_eq!(
        receipt["state"]["zones"]["actor.zone.spent"],
        json!(["lantern_notes"])
    );
    assert_eq!(
        receipt["state"]["zones"]["mark.zone.hand"],
        json!(["tangled_mark"])
    );
    assert_eq!(receipt["outputs"]["ahead"], true);
    assert_eq!(
        receipt["state"]["other_balances"]["mark"]["actor.track.resolve"],
        1
    );
}

#[test]
fn imported_sum_reaches_the_host_plan() {
    let imported = draft(json!({
        "version": 1,
        "revision": "m2-sum",
        "tracks": [{
            "id": "alarm", "label": "Alarm", "min": 0, "max": 4, "initial": 0,
            "owner": "personal", "other_write": true
        }],
        "procedures": [{
            "id": "survey",
            "label": "Survey",
            "player_action": true,
            "steps": [
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
                {"op": "branch", "when": {"all": [
                    {"calc": "gte", "of": [{"read": "die", "reading": "sum"}, {"lit": 1}]},
                    {"calc": "lte", "of": [{"read": "die", "reading": "sum"}, {"lit": 2}]}
                ]}, "then": [{"op": "advance", "track": "alarm", "amount": {"lit": 2}}]}
            ]
        }]
    }));
    let rules = serde_json::from_value(imported.clone()).unwrap();
    for (face, alarm) in [(2, 2), (3, 0)] {
        let played = rehearse(
            &rules,
            serde_json::from_value(json!({"seed": 1, "commands": [{
                "kind": "play", "seat": "actor.seat.player",
                "action": "actor.action.survey", "positions": [face]
            }]}))
            .unwrap(),
        )
        .unwrap();
        let receipt = &played["receipts"][0];
        assert_eq!(receipt["accepted"], true, "{receipt}");
        assert_eq!(
            receipt["state"]["balances"]["actor.track.alarm"], alarm,
            "{receipt}"
        );
    }
    let host = enedi_core::document::host_plan(&imported);
    assert_eq!(host["ok"], true, "{host}");
    let steps = host["plan"]["procedures"][0]["steps"].as_array().unwrap();
    assert_eq!(steps[0]["op"], "roll");
    assert_eq!(steps[0]["mode"], "sum");
    assert_eq!(steps[0]["instrument"], "actor.die.survey");
    assert!(host["plan"]["instruments"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["id"] == "actor.die.survey"));
}
