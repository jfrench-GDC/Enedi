use enedi_core::{compile, model::Ruleset, schema};
use serde_json::{json, Value};

fn fixture() -> Value {
    serde_json::from_str(include_str!("harbour.json")).unwrap()
}
fn report(v: Value) -> enedi_core::Report {
    compile(&serde_json::from_value(v).unwrap())
}

#[test]
fn generated_schema_is_current() {
    let checked: Value = serde_json::from_str(include_str!("../ruleset.schema.json")).unwrap();
    assert_eq!(checked, schema());
}
#[test]
fn keeps_the_entire_definition_tree_with_qualified_ids() {
    let input = fixture();
    let compiled = report(input.clone());
    assert!(compiled.diagnostics.is_empty());
    assert_eq!(compiled.plan.unwrap()["rules"], input["rules"]);
    for id in [
        "ada.field.insight",
        "bo.field.insight",
        "lamp.field.light",
        "ada.track.light",
        "lamp.template.brass.ability.ignite",
    ] {
        assert!(compiled.index.contains_key(id));
    }
    assert_eq!(
        compiled.actions["ada.seat.player"],
        ["ada.action.board", "ada.action.signal"]
    );
    assert!(compiled.readers["port.value.price"].contains("lamp.template.brass.ability.ignite"));
}
#[test]
fn no_untyped_play_or_unknown_key() {
    let mut input = fixture();
    input["rules"]["templates"][0]["abilities"][0]["costs"] = json!("one oil");
    assert!(serde_json::from_value::<Ruleset>(input).is_err());
    let mut input = fixture();
    input["rules"]["procedures"][0]["steps"][0]["extra"] = json!(1);
    assert!(serde_json::from_value::<Ruleset>(input).is_err());
}
#[test]
fn invalid_bindings_have_field_paths_and_offer_no_actions() {
    for (ptr, bad, code) in [
        ("/rules/fields/1/owner", json!("ada"), "DUPLICATE_ID"),
        (
            "/rules/procedures/0/steps/3/left/read",
            json!("ada.field.traits"),
            "NON_NUMERIC",
        ),
        (
            "/rules/procedures/0/steps/1/window",
            json!("before"),
            "WINDOW_MISMATCH",
        ),
        (
            "/rules/actions/0/procedure",
            json!("port.procedure.warn"),
            "ENTRY_FORBIDDEN",
        ),
        ("/rules/tables/0/rows/1/low", json!(2), "INVALID_BAND"),
        (
            "/rules/connections/0/to",
            json!("port.place.missing"),
            "INVALID_REFERENCE",
        ),
        ("/rules/resources/0/initial", json!(4), "OUT_OF_RANGE"),
        (
            "/presentation/panels/0/bindings/0",
            json!("missing"),
            "INVALID_BINDING",
        ),
    ] {
        let mut input = fixture();
        *input.pointer_mut(ptr).unwrap() = bad;
        let result = report(input);
        assert!(result.plan.is_none() && result.digest.is_none() && result.actions.is_empty());
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == code && ptr.starts_with(&d.path)),
            "{ptr} {:?}",
            result.diagnostics
        );
    }
}
#[test]
fn automation_defaults_to_automated_and_changes_executable_identity() {
    let mut input = fixture();
    let original = report(input.clone()).digest;
    input["rules"]["procedures"][0]
        .as_object_mut()
        .unwrap()
        .remove("automation_level");
    assert_eq!(original, report(input.clone()).digest);
    input["rules"]["procedures"][0]["automation_level"] = json!("assisted");
    assert_ne!(original, report(input).digest);
}

#[test]
fn price_reaches_the_action_via_the_template_ability() {
    let compiled = report(fixture());
    let hits = &compiled.affected["port.value.price"];
    assert!(hits.contains("lamp.template.brass.ability.ignite"));
    assert!(hits.contains("ada.procedure.board"));
    assert!(hits.contains("ada.action.board"));
    assert!(!hits.contains("port.procedure.warn"));
}
#[test]
fn costs_guards_helpers_and_book_links_compile_when_the_references_exist() {
    let compiled = report(fixture());
    assert!(
        compiled.diagnostics.is_empty(),
        "{:?}",
        compiled.diagnostics
    );
    let rules = &compiled.plan.unwrap()["rules"];
    assert_eq!(
        rules["procedures"][0]["costs"][0]["account"],
        "ada.resource.oil"
    );
    assert_eq!(rules["procedures"][0]["available"]["kind"], "compare");
    assert_eq!(
        rules["procedures"][0]["steps"][3]["pass"][0]["procedure"],
        "port.procedure.warn"
    );
    assert_eq!(rules["procedures"][1]["access"], "helper");
    assert_eq!(
        rules["procedures"][2]["available"]["procedure"],
        "port.procedure.warn"
    );
    assert_eq!(
        rules["procedures"][4]["available"]["fact"],
        "port.fact.chart"
    );
    assert_eq!(rules["book_links"][0]["entry"], "board");
    assert_eq!(rules["book_entries"][0]["chapter"], "play");
}

#[test]
fn broken_cost_guard_helper_and_book_link_are_reference_diagnostics() {
    for (ptr, bad) in [
        (
            "/rules/procedures/0/costs/0/account",
            json!("ada.resource.missing"),
        ),
        (
            "/rules/procedures/0/available/left/read",
            json!("ada.track.missing"),
        ),
        (
            "/rules/procedures/2/available/procedure",
            json!("port.procedure.missing"),
        ),
        (
            "/rules/procedures/4/available/fact",
            json!("port.fact.missing"),
        ),
        (
            "/rules/procedures/0/steps/3/pass/0/procedure",
            json!("port.procedure.missing"),
        ),
        ("/rules/book_links/0/entry", json!("missing")),
    ] {
        let mut input = fixture();
        *input.pointer_mut(ptr).unwrap() = bad;
        let result = report(input);
        assert!(result.plan.is_none() && result.actions.is_empty(), "{ptr}");
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == "INVALID_REFERENCE" && ptr.starts_with(&d.path)),
            "{ptr} {:?}",
            result.diagnostics
        );
    }
}

#[test]
fn automation_and_cycles_are_checked_through_calls() {
    let mut v = fixture();
    v["rules"]["procedures"][1]["automation_level"] = json!("manual");
    let result = report(v.clone());
    assert!(result
        .diagnostics
        .iter()
        .any(|d| d.code == "EXTERNAL_DECISION"));
    v["rules"]["procedures"][1]["steps"][0]["effect"] =
        json!({"op":"call","procedure":"port.procedure.warn"});
    let result = report(v);
    assert!(result
        .diagnostics
        .iter()
        .any(|d| d.code == "UNBOUNDED_CALL"));
    assert!(result.plan.is_none());
}
