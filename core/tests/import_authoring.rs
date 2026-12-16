use enedi_core::compile;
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
        {"op":"branch","when":{"calc":"gte","of":[{"read":"roll","reading":"margin"},{"lit":0}]},
         "then":[{"op":"commit"}],"else":[]}
    ]));
    let err = import_checks(&profile(body)).unwrap_err();
    assert!(err.contains("unsupported condition"), "{err}");
}
