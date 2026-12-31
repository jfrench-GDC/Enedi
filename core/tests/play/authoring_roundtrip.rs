//! P1A-09. A Studio document, the Rust ruleset, and the installed host plan.
//!
//! The saved document is `authoring_v2`. The Rust compiler lowers it to the
//! procedure plan the host installs. Reopening that document and that campaign
//! keeps the same identities and the same play. `import_checks` stays the
//! procedure-only importer and is not this path.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

fn studio_book() -> Value {
    json!({
        "id": "lamp",
        "name": "Lamp",
        "family": "blank",
        "sheet": "written",
        "characters": [{"id": "ada", "name": "Ada", "nerve": 2}],
        "kit": {
            "items": {
                "lamp": {
                    "id": "lamp",
                    "name": "Lamp",
                    "light": 2,
                    "plays": [
                        {
                            "name": "Shine",
                            "cost": {"resource": "light", "amount": 1},
                            "effect": {
                                "operation": "move",
                                "target": "ally",
                                "amount": 1,
                                "parameters": {}
                            }
                        }
                    ]
                }
            }
        },
        "world": {"climates": {"fog": {"label": "Fog", "severity": 1}}},
        "rules": {"target": 11},
        "procedures": {
            "version": 1,
            "revision": "compare",
            "resources": [
                {
                    "id": "light",
                    "label": "Light",
                    "min": 0,
                    "max": 6,
                    "initial": 1,
                    "owner": "personal"
                }
            ],
            "procedures": [
                {
                    "id": "search",
                    "label": "Search",
                    "player_action": true,
                    "steps": [{"op": "adjust", "resource": "light", "amount": {"lit": -1}}]
                }
            ]
        },
        "layout": {"player": {"play": ["actions"]}, "gm": {"scene": ["actions"]}},
        "book": {"advice": [{"id": "bell", "rule": "search", "text": "Sound it."}]}
    })
}

/// Editor path: compile the Studio book, then save the authoring document. The
/// document that was saved, and what the file gives back.
fn save_document(shelf: &Shelf) -> (Value, Value) {
    let bundle = call("bundle", json!([studio_book()]));
    assert!(bundle.on("ok"), "{}", bundle["diagnostics"]);
    let path = shelf.path().join("lamp.authoring.json");
    std::fs::write(&path, bundle["draft"].to_string()).unwrap();
    (bundle["draft"].clone(), read_json(&path))
}

fn assert_stable(document: &Value, ruleset: &Value, plan: &Value) -> Value {
    let rules = &document["rules"];
    assert_eq!(ruleset["format"], "authoring_v2");
    assert_eq!(
        ruleset["rules"], *rules,
        "the Rust ruleset changed the saved document"
    );
    let presents = &plan["presents"];
    assert_eq!(presents["owners"], rules["owners"], "owners changed");
    assert_eq!(presents["actions"], rules["actions"], "actions changed");
    assert_eq!(presents["seats"], rules["seats"], "seats changed");
    assert_eq!(
        presents["book_links"], rules["book_links"],
        "book links changed"
    );
    assert_eq!(
        presents["book_entries"], rules["book_entries"],
        "book entries changed"
    );
    let hosted = object(
        plan["resources"]
            .rows()
            .iter()
            .map(|row| (text(&row["id"]), row["initial"].clone())),
    );
    for row in rules["resources"].rows() {
        let ident = format!("{}.{}", text(&row["owner"]), text(&row["id"]));
        assert_eq!(hosted[&ident], row["initial"], "resource {ident} changed");
    }
    for row in rules["fields"].rows() {
        let ident = format!("{}.{}", text(&row["owner"]), text(&row["id"]));
        assert_eq!(
            hosted[&ident], row["initial"]["number"],
            "field {ident} changed"
        );
    }
    let procedures = set(plan["procedures"].rows().iter().map(|row| &row["id"]));
    assert_eq!(
        procedures,
        set(rules["procedures"].rows().iter().map(|row| &row["id"])),
        "procedures changed"
    );
    let values = object(
        plan["values"]
            .rows()
            .iter()
            .map(|row| (text(&row["id"]), row["initial"].clone())),
    );
    for row in rules["values"].rows() {
        let ident = format!("{}.{}", text(&row["owner"]), text(&row["id"]));
        assert_eq!(
            values[&ident], row["initial"]["number"],
            "value {ident} changed"
        );
    }
    hosted
}

/// A table that plays the lowered plan, with Ada seated.
fn install(plan: &Value) -> Table {
    one_room(
        plan,
        "lamp",
        json!([{"id": "ada", "name": "Ada", "hp": 10}]),
        Dice::Faces(vec![]),
    )
}

fn balance(session: &Value, resource: &str, owner: &str) -> Value {
    let key = cell(owner, resource);
    let values = &session["values"];
    assert!(values.has(&key), "{resource} missing from {values}");
    values[&key].clone()
}

/// P1A-09. Identities survive the round trip, and search spends the same light.
#[test]
fn the_document_ruleset_and_host_plan_keep_one_play() {
    let shelf = &Shelf::new();
    let (saved, opened) = save_document(shelf);
    let compiled = call("author", json!([opened]));
    let lowered = call("host_plan", json!([opened]));
    assert_eq!(compiled["diagnostics"], json!([]));
    assert!(lowered.on("ok"), "{}", lowered["diagnostics"]);
    assert_eq!(lowered["ruleset"], compiled["plan"]);
    let hosted = assert_stable(&opened, &compiled["plan"], &lowered["plan"]);
    assert_eq!(hosted["ada.nerve"], 2);
    assert_eq!(hosted["lamp.light"], 2);
    assert_eq!(hosted["fog.severity"], 1);
    assert_eq!(hosted["actor.light"], 1);
    let resource = by_id(&lowered["plan"]["resources"], "actor.light");
    assert_eq!(resource["owner"], "personal");
    assert_eq!(saved, opened);

    let engine = install(&lowered["plan"]);
    engine.act("ada", "search", json!({"command_id": "search-1"}));
    let session = engine.session();
    assert_eq!(balance(&session, "actor.light", "ada"), 0);
    assert!(!session["values"].has(cell("shared", "actor.light")));
    assert_eq!(balance(&session, "ada.nerve", "shared"), 2);
    assert_eq!(balance(&session, "lamp.light", "shared"), 2);
    assert_eq!(balance(&session, "fog.severity", "shared"), 1);
    let stored = engine.document();
    assert_eq!(
        stored["presents"]["book_links"],
        opened["rules"]["book_links"]
    );

    let unknown = call(
        "host_plan",
        json!([merged(&opened, json!({"format": "authoring_v1"}))]),
    );
    assert!(unknown.at("plan").is_null());
    assert_eq!(unknown["diagnostics"][0]["code"], "UNKNOWN_FORMAT");
    assert_eq!(
        unknown["diagnostics"][0]["message"],
        "unknown format \"authoring_v1\"; expected authoring_v2"
    );
    let mut missing = opened.clone();
    missing.drop_key("format");
    let refused = call("host_plan", json!([missing]));
    assert!(refused.at("plan").is_null());
    assert_eq!(
        refused["diagnostics"][0]["message"],
        "missing format; expected authoring_v2"
    );

    let imported = call("import_checks", json!([studio_book()]));
    assert_eq!(imported["scope"], "procedures_only");
    assert_eq!(imported["draft"]["rules"]["fields"], json!([]));
    assert_eq!(imported["draft"]["rules"]["book_links"], json!([]));
    assert!(!list(
        imported["draft"]["rules"]["owners"]
            .rows()
            .iter()
            .map(|row| &row["id"])
    )
    .has("ada"));
    assert!(hosted.has("ada.nerve"));
}

/// P1A-09. The saved document and the installed campaign play search the same way.
#[test]
fn reopening_the_document_and_the_campaign_keeps_the_play() {
    let shelf = &Shelf::new();
    let (_, opened) = save_document(shelf);
    let lowered = call("host_plan", json!([opened]));
    assert!(lowered.on("ok"), "{}", lowered["diagnostics"]);
    let engine = install(&lowered["plan"]);
    engine.act("ada", "search", json!({"command_id": "search-1"}));
    let spent = balance(&engine.session(), "actor.light", "ada");
    assert_eq!(spent, 0);
    let installed = engine.document();

    let reopened = read_json(&shelf.path().join("lamp.authoring.json"));
    let again = call("host_plan", json!([reopened]));
    assert!(again.on("ok"), "{}", again["diagnostics"]);
    assert_stable(&reopened, &again["ruleset"], &again["plan"]);
    let fresh = install(&again["plan"]);
    fresh.act("ada", "search", json!({"command_id": "search-again"}));
    assert_eq!(balance(&fresh.session(), "actor.light", "ada"), spent);
    assert_eq!(balance(&fresh.session(), "ada.nerve", "shared"), 2);

    engine.reload();
    assert_eq!(engine.document(), installed);
    assert_eq!(
        installed["presents"]["book_links"],
        reopened["rules"]["book_links"]
    );
    assert_eq!(installed["presents"]["owners"], reopened["rules"]["owners"]);
    assert_eq!(
        set(installed["procedures"].rows().iter().map(|row| &row["id"])),
        set(reopened["rules"]["procedures"]
            .rows()
            .iter()
            .map(|row| &row["id"]))
    );
    let repeated = engine.act("ada", "search", json!({"command_id": "search-1"}));
    assert!(repeated.on("duplicate"));
    assert_eq!(balance(&engine.session(), "actor.light", "ada"), spent);
}
