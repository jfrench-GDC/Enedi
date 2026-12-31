//! Cancel opposition icons after committing lantern notes.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Strength is the authored play icon count on the committed card. Opposition is
//! the sum of matching icons on the hidden opposition pile. Win when strength is
//! greater, loss when under, tie when equal. Opposition icons defend passively
//! and are not consumed. Each seat keeps a personal hand. The opposition hand is
//! not offered as a player action from this seat. Catalog hand privacy stays on
//! the kernels host. Lantern Struggle stays declarative.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

fn zones_of(engine: &Table, actor: &str) -> Value {
    let mut stored = engine.session()["zones"].or(json!({}));
    for zone in ["hand", "spent"] {
        let key = format!("{actor}/{zone}");
        if stored.has(&key) {
            stored[zone] = stored[&key].clone();
        }
    }
    stored.clone()
}

fn pile(engine: &Table, actor: &str, zone: &str) -> Value {
    let zones = zones_of(engine, "ada");
    let key = format!("{actor}/{zone}");
    if zones.has(&key) {
        return zones[&key].clone();
    }
    zones[zone].clone()
}

fn shown_of(result: &Value, actor: &str, doc: &Value) -> Value {
    call(
        "zones",
        json!([
            doc.or(book("lantern_icons", json!({}))),
            result["zones"],
            actor
        ]),
    )
}

fn action_ids(engine: &Table, actor: &str) -> Value {
    list(
        engine.panel(actor)["actions"]
            .rows()
            .iter()
            .map(|row| &row["id"]),
    )
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_compares_and_marks_only_a_win() {
    let mut doc = book("lantern_icons", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let interpret = by_id_mut(&mut doc["procedures"], "interpret");
    assert_eq!(
        interpret["steps"][0],
        json!({"op": "move", "card": "lantern_notes", "from": "hand", "to": "spent"})
    );
    assert_eq!(interpret["steps"][1]["op"], "compare");
    assert_eq!(
        interpret["steps"][1]["left"],
        json!({"ref": "card.lantern_notes", "reading": "icons", "at": {"lit": "scroll"}})
    );
    assert_eq!(
        interpret["steps"][1]["right"],
        json!({"ref": "zone.opposition", "reading": "icons", "at": {"lit": "scroll"}})
    );
    let mut standin = book("lantern_icons", json!({}));
    standin["values"] = json!([
        {"id": "strength", "label": "Strength", "type": "number", "initial": 2},
        {"id": "opposition", "label": "Opposition", "type": "number", "initial": 1}
    ]);
    standin["procedures"][0]["steps"][1]["left"] = json!({"ref": "value.strength"});
    standin["procedures"][0]["steps"][1]["right"] = json!({"ref": "value.opposition"});
    let interpret = by_id_mut(&mut standin["procedures"], "interpret");
    assert_eq!(
        interpret["steps"][1]["left"],
        json!({"ref": "value.strength"})
    );
    assert_eq!(
        interpret["steps"][1]["right"],
        json!({"ref": "value.opposition"})
    );
    assert_eq!(
        interpret["steps"][2]["value"],
        json!({"calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}]})
    );
    let grant = interpret["steps"]
        .rows()
        .iter()
        .find(|step| step["op"] == "branch" && step["when"] == json!({"ref": "success"}))
        .unwrap()
        .clone();
    assert_eq!(
        grant["then"],
        json!([{"op": "adjust", "resource": "mark", "amount": {"lit": 1}}])
    );
    assert!(interpret["player_action"].truthy());
    assert_eq!(
        list(
            doc["procedures"]
                .rows()
                .iter()
                .filter(|row| row["player_action"].truthy())
                .map(|row| &row["id"])
        ),
        json!(["interpret"])
    );
    assert_eq!(
        list(doc["zones"].rows().iter().map(|zone| &zone["id"])),
        json!(["hand", "spent", "opposition"])
    );
    let profile = json!({
        "id": "lantern-icons",
        "name": "Lantern icons",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = by_id(&host["plan"]["document"]["procedures"], "interpret");
    assert_eq!(stored["steps"][0]["op"], "move");
    assert_eq!(stored["steps"][1]["op"], "compare");

    let won = run(&doc, "interpret", json!({}), json!({"actor": "ada"}));
    assert_eq!(won["status"], "completed");
    let shown = shown_of(&won, "ada", &Value::Null);
    assert_eq!(shown["hand"], json!([]));
    assert_eq!(shown["spent"], json!(["lantern_notes"]));
    assert_eq!(won["zones"]["hand"], json!([]));
    assert_eq!(won["zones"]["spent"], json!(["lantern_notes"]));
    assert_eq!(won["zones"]["ada/hand"], json!([]));
    assert_eq!(won["zones"]["ada/spent"], json!(["lantern_notes"]));
    assert_eq!(won["zones"]["opposition"], json!(["tangled_mark"]));
    assert!(won["outputs"].on("success"));
    assert_eq!(won["outputs"]["margin"], 1);
    assert_eq!(won["outputs"]["mark"], 1);
    assert_eq!(won["values"]["[\"ada\", \"mark\"]"], 1);

    let tied_doc = book("lantern_icons", json!({"strength": 1, "opposition": 1}));
    let tied = run(&tied_doc, "interpret", json!({}), json!({"actor": "ada"}));
    assert_eq!(tied["status"], "completed");
    assert_eq!(tied["zones"]["opposition"], json!(["tangled_mark"]));
    assert!(tied["outputs"].off("success"));
    assert_eq!(tied["outputs"]["margin"], 0);
    assert_eq!(tied["outputs"]["mark"], 0);
    assert_eq!(tied["values"]["[\"ada\", \"mark\"]"], 0);

    let lost = run(
        &book("lantern_icons", json!({"strength": 1, "opposition": 2})),
        "interpret",
        json!({}),
        json!({"actor": "ada"}),
    );
    assert_eq!(lost["status"], "completed");
    assert_eq!(lost["zones"]["opposition"], json!(["tangled_mark"]));
    assert!(lost["outputs"].off("success"));
    assert_eq!(lost["outputs"]["margin"], -1);
    assert_eq!(lost["outputs"]["mark"], 0);
    assert_eq!(lost["values"]["[\"ada\", \"mark\"]"], 0);

    let mut already = book("lantern_icons", json!({}));
    already["resources"][0]["initial"] = json!(1);
    let refused = run(&already, "interpret", json!({}), json!({"actor": "ada"}));
    assert_eq!(refused["status"], "refused");
    assert_eq!(refused["reason"], "unavailable");
    let held = shown_of(&refused, "ada", &Value::Null);
    assert_eq!(held["hand"], json!(["lantern_notes"]));
    assert_eq!(held["spent"], json!([]));
    assert_eq!(refused["zones"]["hand"], json!(["lantern_notes"]));
    assert_eq!(refused["zones"]["spent"], json!([]));
    assert_eq!(refused["zones"]["opposition"], json!(["tangled_mark"]));
    assert_eq!(refused["values"]["[\"ada\", \"mark\"]"], 1);

    let mut renamed = book("lantern_icons", json!({}));
    renamed["zones"][0]["id"] = json!("grip");
    renamed["zones"][1]["id"] = json!("used");
    renamed["zones"][2]["id"] = json!("foe");
    let interpret = &mut renamed["procedures"][0];
    interpret["steps"][0]["from"] = json!("grip");
    interpret["steps"][0]["to"] = json!("used");
    interpret["steps"][1]["right"]["ref"] = json!("zone.foe");
    let renamed_won = run(&renamed, "interpret", json!({}), json!({"actor": "ada"}));
    assert_eq!(renamed_won["status"], "completed");
    assert!(renamed_won["outputs"].on("success"));
    assert_eq!(renamed_won["outputs"]["margin"], 1);
}

fn open(shelf: &Shelf, campaign: &str, doc: &Value) -> Table {
    let doc = if doc.is_null() {
        book("lantern_icons", json!({}))
    } else {
        doc.clone()
    };
    shelf.save(json!({
        "id": "lantern-icons",
        "name": "Lantern icons",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Archive",
        "ruleset": "lantern-icons",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}]
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn the_compiler_keeps_move_then_compare_and_the_pin_keeps_a_branch() {
    let shelf = &Shelf::new();
    let doc = book("lantern_icons", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let mut profile = json!({
        "id": "lantern-icons",
        "name": "Lantern icons",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let mut stored = by_id(&host["plan"]["document"]["procedures"], "interpret").clone();
    assert_eq!(stored["steps"][0]["op"], "move");
    assert_eq!(stored["steps"][0]["card"], "lantern_notes");
    assert_eq!(stored["steps"][1]["op"], "compare");
    assert_eq!(
        stored["steps"][1]["left"],
        json!({"ref": "card.lantern_notes", "reading": "icons", "at": {"lit": "scroll"}})
    );
    assert_eq!(
        stored["steps"][1]["right"],
        json!({"ref": "zone.opposition", "reading": "icons", "at": {"lit": "scroll"}})
    );
    let mut standin = book("lantern_icons", json!({}));
    standin["values"] = json!([
        {"id": "strength", "label": "Strength", "type": "number", "initial": 2},
        {"id": "opposition", "label": "Opposition", "type": "number", "initial": 1}
    ]);
    standin["procedures"][0]["steps"][1]["left"] = json!({"ref": "value.strength"});
    standin["procedures"][0]["steps"][1]["right"] = json!({"ref": "value.opposition"});
    profile["procedures"] = standin.clone();
    host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    stored = by_id(&host["plan"]["document"]["procedures"], "interpret").clone();
    assert_eq!(stored["steps"][1]["left"], json!({"ref": "value.strength"}));
    assert_eq!(
        stored["steps"][1]["right"],
        json!({"ref": "value.opposition"})
    );
    profile["procedures"] = doc.clone();
    assert_eq!(
        stored["steps"][2]["value"],
        json!({"calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}]})
    );
    let mut branched = book("lantern_icons", json!({}));
    let moved = branched["procedures"][0]["steps"][0].clone();
    branched["procedures"][0]["steps"][0] = json!({
        "op": "branch",
        "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
        "then": [{"op": "commit"}],
        "else": [moved]
    });
    profile["procedures"] = branched.clone();
    let imported = call("import_checks", json!([profile]));
    assert_eq!(imported["scope"], "procedure_document");
    assert_eq!(diagnose(&branched), json!([]));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"],
        "move"
    );
    let engine = open(shelf, "lantern-icons-branched", &branched);
    let held = engine.act(
        "ada",
        "interpret",
        json!({"command_id": "lantern-icons-branched"}),
    );
    assert_eq!(held["outcome"]["id"], "success");
    assert_eq!(pile(&engine, "ada", "spent"), json!(["lantern_notes"]));
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("bo", "mark"), 0);
}

#[test]
fn the_pin_keeps_a_branch_that_takes_its_first_arm() {
    let shelf = &Shelf::new();
    let doc = book("lantern_icons", json!({}));
    let mut profile = json!({
        "id": "lantern-icons",
        "name": "Lantern icons",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut branched = book("lantern_icons", json!({}));
    let moved = branched["procedures"][0]["steps"][0].clone();
    branched["procedures"][0]["steps"][0] =
        json!({"op": "branch", "when": {"lit": true, "type": "boolean"}, "then": [moved]});
    profile["procedures"] = branched.clone();
    let imported = call("import_checks", json!([profile]));
    assert_eq!(imported["scope"], "procedure_document");
    assert_eq!(diagnose(&branched), json!([]));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"],
        "move"
    );
    let engine = open(shelf, "lantern-icons-branched", &branched);
    let held = engine.act(
        "ada",
        "interpret",
        json!({"command_id": "lantern-icons-branched"}),
    );
    assert_eq!(held["outcome"]["id"], "success");
    assert_eq!(pile(&engine, "ada", "spent"), json!(["lantern_notes"]));
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("bo", "mark"), 0);
}

#[test]
fn a_new_campaign_cancels_icons_and_refuses_a_missing_card() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "lantern-icons-rust", &Value::Null);
    let offer = engine.offer("ada", "interpret");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(
        action_ids(&engine, "ada")
            .rows()
            .iter()
            .filter(|row| **row == "interpret")
            .count(),
        1
    );
    assert!(!action_ids(&engine, "ada").has("opposition"));
    let mut counts = object(
        engine.panel("ada")["zones"]
            .rows()
            .iter()
            .map(|row| (text(&row["id"]), row["count"].clone())),
    );
    assert_eq!(counts["hand"], 1);
    assert_eq!(counts["spent"], 0);
    assert!(!counts.has("opposition"));
    counts = object(
        book("lantern_icons", json!({}))["zones"]
            .rows()
            .iter()
            .map(|zone| (text(&zone["id"]), zone["initial"].or(json!([])).len())),
    );
    assert_eq!(counts["opposition"], 1);

    let mut before = engine.game();
    let aimed = denied(|| {
        engine.act(
            "bo",
            "interpret",
            json!({"target": "ada", "command_id": "interpret-ada"}),
        )
    });
    assert!(aimed.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.value("bo", "mark"), 0);

    let held = engine.act("ada", "interpret", json!({"command_id": "interpret-once"}));
    assert!(held.on("hit"));
    assert_eq!(held["outcome"]["id"], "success");
    assert_eq!(pile(&engine, "ada", "hand"), json!([]));
    assert_eq!(pile(&engine, "ada", "spent"), json!(["lantern_notes"]));
    assert_eq!(zones_of(&engine, "ada")["hand"], json!([]));
    assert_eq!(zones_of(&engine, "ada")["spent"], json!(["lantern_notes"]));
    let bo_after = object(
        engine.panel("bo")["zones"]
            .rows()
            .iter()
            .map(|row| (text(&row["id"]), row["count"].clone())),
    );
    assert_eq!(bo_after["hand"], 1);
    assert_eq!(
        zones_of(&engine, "ada")["opposition"],
        json!(["tangled_mark"])
    );
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("bo", "mark"), 0);
    assert_eq!(
        engine.offer("ada", "interpret")["blocked"],
        "Requirement not met"
    );
    assert!(engine.offer("bo", "interpret").off("blocked"));
    assert!(!action_ids(&engine, "ada").has("opposition"));

    before = engine.game();
    let refused =
        denied(|| engine.act("ada", "interpret", json!({"command_id": "interpret-again"})));
    assert!(refused.contains("Requirement not met"));
    assert_eq!(engine.game(), before);
    assert_eq!(pile(&engine, "ada", "hand"), json!([]));
    assert_eq!(pile(&engine, "ada", "spent"), json!(["lantern_notes"]));
    assert_eq!(zones_of(&engine, "ada")["hand"], json!([]));
    assert_eq!(zones_of(&engine, "ada")["spent"], json!(["lantern_notes"]));
    assert_eq!(
        zones_of(&engine, "ada")["opposition"],
        json!(["tangled_mark"])
    );
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("bo", "mark"), 0);

    before = engine.game();
    let other = denied(|| {
        engine.act(
            "bo",
            "interpret",
            json!({"target": "ada", "command_id": "interpret-bo-aimed"}),
        )
    });
    assert!(other.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.value("bo", "mark"), 0);

    let other = engine.act("bo", "interpret", json!({"command_id": "interpret-bo"}));
    assert!(other.on("hit"));
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(pile(&engine, "bo", "spent"), json!(["lantern_notes"]));
    assert_eq!(
        zones_of(&engine, "ada")["opposition"],
        json!(["tangled_mark"])
    );

    let mut shared = book("lantern_icons", json!({}));
    for zone in shared["zones"].rows_mut() {
        zone.drop_key("owner");
        zone.drop_key("visibility");
    }
    let older = open(shelf, "lantern-icons-shared", &shared);
    let held_shared = older.act(
        "ada",
        "interpret",
        json!({"command_id": "interpret-shared-ada"}),
    );
    assert!(held_shared.on("hit"));
    assert_eq!(zones_of(&older, "ada")["hand"], json!([]));
    before = older.game();
    let other = denied(|| older.act("bo", "interpret", json!({"command_id": "interpret-bo"})));
    assert!(other.contains("Check the action bindings"));
    assert_eq!(older.game(), before);
    assert_eq!(older.value("bo", "mark"), 0);
    assert_eq!(
        zones_of(&older, "ada")["opposition"],
        json!(["tangled_mark"])
    );

    engine.replays();

    let restored = engine.reopened_with(Dice::Faces(vec![]));
    assert_eq!(pile(&restored, "ada", "hand"), json!([]));
    assert_eq!(pile(&restored, "ada", "spent"), json!(["lantern_notes"]));
    assert_eq!(pile(&restored, "bo", "spent"), json!(["lantern_notes"]));
    assert_eq!(zones_of(&restored, "ada")["hand"], json!([]));
    assert_eq!(
        zones_of(&restored, "ada")["spent"],
        json!(["lantern_notes"])
    );
    assert_eq!(
        zones_of(&restored, "ada")["opposition"],
        json!(["tangled_mark"])
    );
    assert_eq!(restored.value("ada", "mark"), 1);
    assert_eq!(restored.value("bo", "mark"), 1);
    assert_eq!(
        restored.offer("ada", "interpret")["blocked"],
        "Requirement not met"
    );
    assert!(!action_ids(&restored, "ada").has("opposition"));
}

#[test]
fn reload_keeps_the_other_seat_mark_until_that_seat_plays() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "lantern-icons-rust-reload", &Value::Null);
    let held = engine.act("ada", "interpret", json!({"command_id": "interpret-once"}));
    assert!(held.on("hit"));
    assert_eq!(engine.value("ada", "mark"), 1);
    assert_eq!(engine.value("bo", "mark"), 0);
    let restored = engine.reopened_with(Dice::Faces(vec![]));
    assert_eq!(restored.value("ada", "mark"), 1);
    assert_eq!(restored.value("bo", "mark"), 0);
    assert_eq!(
        restored.offer("ada", "interpret")["blocked"],
        "Requirement not met"
    );
    assert!(restored.offer("bo", "interpret").off("blocked"));
    assert!(!action_ids(&restored, "ada").has("opposition"));
}
