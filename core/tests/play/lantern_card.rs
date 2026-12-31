//! Commit lantern notes from this seat's hand and mark the struggle.
//!
//! The catalog decision is recorded here before a procedures campaign plays it.
//! Committing a card spends it from that seat's personal hand. Each seat keeps
//! its own hand. The opposition pile stays hidden from the other seats. Matching
//! icons on the opposition hand are passive defence and are not consumed.
//! Opposition icon cancellation stays on the catalog kernels host. Lantern
//! Struggle stays declarative.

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

fn shown_of(result: &Value, actor: &str) -> Value {
    call(
        "zones",
        json!([book("lantern_card", json!({})), result["zones"], actor]),
    )
}

// The book itself, before a table plays it.

#[test]
fn the_procedure_moves_the_card_and_marks_the_seat() {
    let doc = book("lantern_card", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let interpret = by_id(&doc["procedures"], "interpret");
    assert_eq!(
        interpret["steps"][0],
        json!({"op": "move", "card": "lantern_notes", "from": "hand", "to": "spent"})
    );
    assert_eq!(interpret["steps"][1]["op"], "adjust");
    assert_eq!(interpret["steps"][1]["resource"], "mark");
    assert_eq!(
        interpret["available"],
        json!({"calc": "eq", "of": [{"ref": "resource.mark"}, {"lit": 0}]})
    );
    let profile = json!({
        "id": "lantern-card",
        "name": "Lantern card",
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
    assert_eq!(stored["steps"][0]["card"], "lantern_notes");

    let played = run(&doc, "interpret", json!({}), json!({"actor": "ada"}));
    assert_eq!(played["status"], "completed");
    let shown = shown_of(&played, "ada");
    assert_eq!(shown["hand"], json!([]));
    assert_eq!(shown["spent"], json!(["lantern_notes"]));
    assert_eq!(played["zones"]["hand"], json!([]));
    assert_eq!(played["zones"]["spent"], json!(["lantern_notes"]));
    assert_eq!(played["zones"]["ada/hand"], json!([]));
    assert_eq!(played["zones"]["ada/spent"], json!(["lantern_notes"]));
    assert_eq!(played["zones"]["opposition"], json!(["tangled_mark"]));
    assert_eq!(played["values"]["[\"ada\", \"mark\"]"], 1);

    let mut already = book("lantern_card", json!({}));
    already["resources"][0]["initial"] = json!(1);
    let refused = run(&already, "interpret", json!({}), json!({"actor": "ada"}));
    assert_eq!(refused["status"], "refused");
    assert_eq!(refused["reason"], "unavailable");
    let held = shown_of(&refused, "ada");
    assert_eq!(held["hand"], json!(["lantern_notes"]));
    assert_eq!(held["spent"], json!([]));
    assert_eq!(refused["zones"]["hand"], json!(["lantern_notes"]));
    assert_eq!(refused["zones"]["spent"], json!([]));
    assert_eq!(refused["zones"]["opposition"], json!(["tangled_mark"]));
    assert_eq!(refused["values"]["[\"ada\", \"mark\"]"], 1);
}

#[test]
fn an_older_shared_hand_stays_shared() {
    let mut doc = book("lantern_card", json!({}));
    for zone in doc["zones"].rows_mut() {
        zone.drop_key("owner");
        zone.drop_key("visibility");
    }
    let played = run(&doc, "interpret", json!({}), json!({"actor": "ada"}));
    assert_eq!(played["status"], "completed");
    assert_eq!(played["zones"]["hand"], json!([]));
    assert_eq!(played["zones"]["spent"], json!(["lantern_notes"]));
    assert!(!played["zones"].has("ada/hand"));
    assert_eq!(played["values"]["[\"ada\", \"mark\"]"], 1);
}

fn open(shelf: &Shelf, campaign: &str, doc: &Value) -> Table {
    let doc = if doc.is_null() {
        book("lantern_card", json!({}))
    } else {
        doc.clone()
    };
    shelf.save(json!({
        "id": "lantern-card",
        "name": "Lantern card",
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Archive",
        "ruleset": "lantern-card",
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}]
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn the_compiler_moves_the_card_and_the_pin_keeps_a_branch() {
    let shelf = &Shelf::new();
    let doc = book("lantern_card", json!({}));
    assert_eq!(diagnose(&doc), json!([]));
    let mut profile = json!({
        "id": "lantern-card",
        "name": "Lantern card",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut imported = call("import_checks", json!([profile]));
    let steps = by_id(&imported["draft"]["rules"]["procedures"], "interpret")["steps"].clone();
    assert_eq!(
        steps[0]["effect"],
        json!({
            "op": "move",
            "card": "lantern_notes",
            "from": "actor.zone.hand",
            "to": "actor.zone.spent"
        })
    );
    assert_eq!(steps[1]["effect"]["account"], "actor.resource.mark");
    assert_eq!(steps[1]["effect"]["delta"], json!({"literal": 1}));
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let stored = &host["plan"]["document"]["procedures"][0];
    assert_eq!(stored["steps"][0]["op"], "move");
    assert_eq!(stored["steps"][0]["card"], "lantern_notes");
    assert_eq!(stored["steps"][1]["resource"], "mark");
    let mut branched = book("lantern_card", json!({}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"calc": "eq", "of": [{"lit": 0}, {"lit": 1}]},
            "then": [{"op": "commit"}],
            "else": [{"op": "move", "card": "lantern_notes", "from": "hand", "to": "spent"}]
        }
    ]);
    profile["procedures"] = branched.clone();
    imported = call("import_checks", json!([profile]));
    assert_eq!(imported["scope"], "procedure_document");
    assert_eq!(diagnose(&branched), json!([]));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["else"][0]["op"],
        "move"
    );
    let engine = open(shelf, "lantern-branched", &branched);
    let held = engine.act(
        "ada",
        "interpret",
        json!({"command_id": "lantern-branched"}),
    );
    assert_eq!(held["outcome"]["id"], "resolved");
    assert_eq!(pile(&engine, "ada", "spent"), json!(["lantern_notes"]));
    assert_eq!(pile(&engine, "bo", "hand").or(json!([])).len(), 1);
}

#[test]
fn the_pin_keeps_a_branch_that_takes_its_first_arm() {
    let shelf = &Shelf::new();
    let doc = book("lantern_card", json!({}));
    let mut profile = json!({
        "id": "lantern-card",
        "name": "Lantern card",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let mut branched = book("lantern_card", json!({}));
    branched["procedures"][0]["steps"] = json!([
        {
            "op": "branch",
            "when": {"lit": true, "type": "boolean"},
            "then": [{"op": "move", "card": "lantern_notes", "from": "hand", "to": "spent"}]
        }
    ]);
    profile["procedures"] = branched.clone();
    let imported = call("import_checks", json!([profile]));
    assert_eq!(imported["scope"], "procedure_document");
    assert_eq!(diagnose(&branched), json!([]));
    assert_eq!(
        imported["document"]["procedures"][0]["steps"][0]["then"][0]["op"],
        "move"
    );
    let engine = open(shelf, "lantern-branched", &branched);
    let held = engine.act(
        "ada",
        "interpret",
        json!({"command_id": "lantern-branched"}),
    );
    assert_eq!(held["outcome"]["id"], "resolved");
    assert_eq!(pile(&engine, "ada", "spent"), json!(["lantern_notes"]));
    assert_eq!(pile(&engine, "bo", "hand").or(json!([])).len(), 1);
}

#[test]
fn a_new_campaign_commits_the_card_and_refuses_a_missing_one() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "lantern-rust", &Value::Null);
    let offer = engine.offer("ada", "interpret");
    assert_eq!(offer["target"], "self");
    assert!(offer.off("blocked"));
    assert_eq!(engine.value("ada", "mark"), 0);
    assert_eq!(engine.value("bo", "mark"), 0);
    let mut counts = object(
        engine.panel("ada")["zones"]
            .rows()
            .iter()
            .map(|row| (text(&row["id"]), row["count"].clone())),
    );
    assert_eq!(counts["hand"], 1);
    assert_eq!(counts["spent"], 0);
    assert!(!counts.has("opposition"));
    let bo_counts = object(
        engine.panel("bo")["zones"]
            .rows()
            .iter()
            .map(|row| (text(&row["id"]), row["count"].clone())),
    );
    assert_eq!(bo_counts["hand"], 1);
    assert!(!bo_counts.has("opposition"));
    counts = object(
        book("lantern_card", json!({}))["zones"]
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
    assert_eq!(held["outcome"]["id"], "resolved");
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
    assert_eq!(other["outcome"]["id"], "resolved");
    assert_eq!(engine.value("bo", "mark"), 1);
    assert_eq!(pile(&engine, "bo", "spent"), json!(["lantern_notes"]));
    assert_eq!(pile(&engine, "ada", "spent"), json!(["lantern_notes"]));
    assert_eq!(
        zones_of(&engine, "ada")["opposition"],
        json!(["tangled_mark"])
    );

    let mut shared = book("lantern_card", json!({}));
    for zone in shared["zones"].rows_mut() {
        zone.drop_key("owner");
        zone.drop_key("visibility");
    }
    let older = open(shelf, "lantern-rust-shared", &shared);
    let held_shared = older.act(
        "ada",
        "interpret",
        json!({"command_id": "interpret-shared-ada"}),
    );
    assert_eq!(held_shared["outcome"]["id"], "resolved");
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
}

#[test]
fn reload_keeps_the_other_seat_mark_until_that_seat_plays() {
    let shelf = &Shelf::new();
    let engine = open(shelf, "lantern-rust-reload", &Value::Null);
    let held = engine.act("ada", "interpret", json!({"command_id": "interpret-once"}));
    assert_eq!(held["outcome"]["id"], "resolved");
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
}
