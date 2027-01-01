//! Compilation of rulebooks for requirements 06 and 10.

use serde_json::json;

use crate::table::*;

/// 06. Valid costs, guards, and helpers compile.
#[test]
fn valid_costs_guards_and_helpers_compile() {
    let document = read_json(&repository().join("core/tests/harbour.json"));
    let report = call("author", json!([document]));
    assert_eq!(report["diagnostics"], json!([]));
    let rules = &report["plan"]["rules"];
    let board = &rules["procedures"][0];
    let helper = &rules["procedures"][1];
    assert_eq!(board["costs"][0]["account"], "ada.resource.oil");
    assert_eq!(board["available"]["kind"], "compare");
    assert_eq!(
        board["steps"][3]["pass"][0]["procedure"],
        "port.procedure.warn"
    );
    assert_eq!(helper["access"], "helper");
    assert_eq!(helper["id"], "warn");
}

/// 10. A book with no procedures keeps characters, kit, world, engine values, seats, and book links.
#[test]
fn a_book_with_no_procedures_keeps_its_definitions_and_book_links() {
    let source = json!({
        "name": "Lamp",
        "family": "blank",
        "sheet": "written",
        "kit": {"items": {"lamp": {"id": "lamp", "name": "Lamp", "light": 2}}},
        "characters": [{"id": "ada", "name": "Ada", "nerve": 2}],
        "world": {
            "climates": {"fog": {"label": "Fog", "severity": 1}},
            "places": {
                "room": {"name": "The room", "connections": [{"to": "hall"}]},
                "hall": {"name": "The hall"}
            }
        },
        "rules": {"target": 11},
        "layout": {"player": {"hero": ["actions"]}, "gm": {"scene": ["actions"]}},
        "book": {"advice": [{"id": "bell", "rule": "bell", "text": "Sound it."}]},
        "procedures": {"version": 1, "procedures": []}
    });
    let compiled = call("bundle", json!([source]));
    assert!(compiled.on("ok"), "{}", compiled["diagnostics"]);
    assert_eq!(compiled["counts"]["procedures"], 0);
    let fields = object(
        compiled["draft"]["rules"]["fields"]
            .rows()
            .iter()
            .map(|row| {
                (
                    format!("{}.{}", row["owner"].s(), row["id"].s()),
                    row["initial"]["number"].clone(),
                )
            }),
    );
    assert_eq!(fields["ada.nerve"], 2);
    assert_eq!(fields["lamp.light"], 2);
    assert_eq!(fields["fog.severity"], 1);
    assert_eq!(compiled["draft"]["rules"]["places"].len(), 2);
    assert_eq!(
        compiled["draft"]["rules"]["values"][0]["initial"]["number"],
        11
    );
    let seats = set(compiled["draft"]["rules"]["seats"]
        .rows()
        .iter()
        .map(|row| json!([row["id"], row["role"]])));
    assert!(seats.has(json!(["player", "player"])));
    assert!(seats.has(json!(["gm", "gm"])));
    let link = json!({"procedure": "actor.procedure.bell", "chapter": "book", "entry": "bell"});
    assert_eq!(compiled["draft"]["rules"]["book_links"], json!([link]));
    assert_eq!(
        compiled["report"]["plan"]["rules"]["book_links"],
        json!([link])
    );
    let refused = denied(|| call("import_checks", json!([source])));
    assert!(refused.contains("nonempty"));
}
