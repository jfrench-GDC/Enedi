//! An action's number comes from the source its author chose, never from a shared name.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

fn number(rid: &str, initial: i64, extra: Value) -> Value {
    merged(
        json!({
            "id": rid,
            "label": title(rid),
            "min": 0,
            "max": 20,
            "initial": initial,
            "owner": "personal"
        }),
        &extra,
    )
}

fn action(pid: &str, steps: &Value, extra: Value) -> Value {
    merged(
        json!({
            "id": pid,
            "label": title(pid),
            "actor": "self",
            "player_action": true,
            "inputs": [],
            "outputs": [],
            "steps": steps
        }),
        &extra,
    )
}

fn add(amount: &Value) -> Value {
    json!([{"op": "adjust", "resource": "store", "amount": amount}])
}

/// `push` takes a number called force. A resource and a value share that name.
fn book(source: &str, changes: Value) -> Value {
    let mut slot = json!({"name": "force", "type": "number"});
    if !source.is_empty() {
        slot["source"] = json!({"ref": source});
    }
    merged(
        json!({
            "version": 1,
            "revision": "1",
            "binding_version": 2,
            "resources": [
                number("force", 4, json!({})),
                number("focus", 2, json!({})),
                merged(number("store", 0, json!({})), json!({"max": 99, "owner": "shared"}))
            ],
            "values": [
                {"id": "limit", "type": "number", "initial": 7},
                {"id": "open", "type": "switch", "initial": true}
            ],
            "procedures": [
                action("push", &add(&json!({"ref": "input.force"})), json!({"inputs": [slot]})),
                action("rest", &add(&json!({"lit": 1})), json!({}))
            ]
        }),
        &changes,
    )
}

#[test]
fn a_number_reads_its_chosen_source_and_not_its_namesake() {
    let shelf = &Shelf::new();
    for (at, (source, expected)) in [
        ("resource.focus", 2),
        ("value.limit", 7),
        ("resource.force", 4),
    ]
    .into_iter()
    .enumerate()
    {
        {
            let _case = in_case(json!({"source": source}));
            let name = publish(
                shelf,
                &format!("chosen-{at}"),
                &book(source, json!({})),
                json!({}),
            );
            // The author's document keeps the choice. The table's has it resolved.
            let kept = shelf.book(&name)["procedures"]["procedures"][0].clone();
            assert_eq!(kept["inputs"][0]["source"], json!({"ref": source}));
            let table = at_quay(shelf, &name, json!({}), Dice::Own);
            let pinned = &table.campaign()["document"]["procedures"][0];
            assert_eq!(pinned["inputs"], json!([]));
            assert_eq!(pinned["steps"][0]["amount"], json!({"ref": source}));
            table.play_with("ada", "push", &[], json!({"command_id": "once"}));
            assert_eq!(table.value("ada", "store"), expected);
            table
                .reopened()
                .play_with("ada", "push", &[], json!({"command_id": "once"}));
            assert_eq!(table.value("ada", "store"), expected);
            table.replays();
        }
    }
}

#[test]
fn an_action_that_changes_its_source_uses_the_number_it_started_with() {
    let shelf = &Shelf::new();
    let spent = json!({
        "op": "adjust",
        "resource": "focus",
        "amount": {"calc": "sub", "of": [{"lit": 0}, {"ref": "input.force"}]}
    });
    for (name, steps, cost) in [
        (
            "step",
            joined(json!([spent]), add(&json!({"ref": "input.force"}))),
            json!([]),
        ),
        (
            "cost",
            add(&json!({"ref": "input.force"})),
            json!([{"resource": "focus", "amount": 2}]),
        ),
        (
            "bare",
            joined(json!([spent]), add(&json!({"ref": "force"}))),
            json!([]),
        ),
    ] {
        {
            let _case = in_case(json!({"name": name}));
            let mut chosen = book("resource.focus", json!({}));
            chosen["procedures"][0].update(json!({"steps": steps, "cost": cost}));
            let table = at_quay(
                shelf,
                &publish(shelf, &format!("start-{name}"), &chosen, json!({})),
                json!({}),
                Dice::Own,
            );
            table.play("ada", "push", &[]);
            assert_eq!(
                json!([table.value("ada", "store"), table.value("ada", "focus")]),
                json!([2, 0])
            );
            table.replays();
            // An older book, where the names decide, plays the same.
            let mut older = chosen.clone();
            older.drop_key("binding_version");
            older["procedures"][0]["inputs"][0].drop_key("source");
            older["resources"] = list(
                older["resources"]
                    .rows()
                    .iter()
                    .filter(|row| row["id"] != "force"),
            );
            older = serde_json::from_str::<Value>(
                &older
                    .to_string()
                    .replace("input.force", "input.focus")
                    .replace("\"force\"", "\"focus\""),
            )
            .unwrap();
            if name == "bare" {
                continue;
            }
            let before = at_quay(
                shelf,
                &publish(shelf, &format!("older-{name}"), &older, json!({})),
                json!({}),
                Dice::Own,
            );
            before.play("ada", "push", &[]);
            assert_eq!(
                json!([before.value("ada", "store"), before.value("ada", "focus")]),
                json!([2, 0])
            );
        }
    }
}

#[test]
fn renaming_the_namesake_changes_nothing() {
    let shelf = &Shelf::new();
    let mut document = book("resource.focus", json!({}));
    document["resources"][0]["id"] = json!("vigour");
    let table = at_quay(
        shelf,
        &publish(shelf, "book", &document, json!({})),
        json!({}),
        Dice::Own,
    );
    table.play("ada", "push", &[]);
    assert_eq!(table.value("ada", "store"), 2);
}

#[test]
fn a_number_without_a_usable_source_cannot_be_published() {
    let shelf = &Shelf::new();
    for source in [
        "",
        "resource.gone",
        "value.force",
        "value.open",
        "track.force",
    ] {
        {
            let _case = in_case(json!({"source": source}));
            let document = book(source, json!({}));
            let found = diagnose(&document);
            assert_eq!(
                list(found.rows().iter().map(|row| &row["path"])),
                json!(["procedures.push.inputs.force.source"])
            );
            assert!(denied(|| call("lower", json!([document]))).contains("inputs/0/source"));
            denied(|| {
                shelf.save(json!({
                    "id": "open",
                    "name": "open",
                    "family": "blank",
                    "procedures": document,
                    "procedures_intent": "replace"
                }))
            });
        }
    }
}

#[test]
fn a_requirement_and_a_helper_read_the_chosen_source() {
    let shelf = &Shelf::new();
    let mut document = book("resource.focus", json!({}));
    document["procedures"][0]["available"] =
        json!({"calc": "gte", "of": [{"ref": "input.force"}, {"lit": 3}]});
    document["procedures"][0]["steps"] =
        json!([{"op": "call", "procedure": "add", "inputs": {"force": {"ref": "input.force"}}}]);
    document["procedures"].push(action(
        "add",
        &add(&json!({"ref": "input.force"})),
        json!({"player_action": false, "inputs": [{"name": "force", "type": "number"}]}),
    ));
    // Force is 4 and would pass. Focus is 2 and does not.
    let mut table = at_quay(
        shelf,
        &publish(shelf, "book", &document, json!({})),
        json!({}),
        Dice::Own,
    );
    assert_eq!(table.offer("ada", "push")["blocked"], "Requirement not met");
    assert_eq!(table.offer("ada", "rest")["blocked"], "");
    table.refuses(|| table.play("ada", "push", &[]));
    document["procedures"][0]["available"]["of"][1]["lit"] = json!(2);
    table = at_quay(
        shelf,
        &publish(shelf, "open", &document, json!({})),
        json!({}),
        Dice::Own,
    );
    table.play("ada", "push", &[]);
    assert_eq!(table.value("ada", "store"), 2);
}

#[test]
fn a_helper_call_cannot_override_an_actions_own_source() {
    let shelf = &Shelf::new();
    let mut document = book("resource.focus", json!({}));
    document["procedures"][1]["steps"] =
        json!([{"op": "call", "procedure": "push", "inputs": {"force": {"lit": 9}}}]);
    assert!(
        list(diagnose(&document).rows().iter().map(|row| &row["message"]))
            .has("the called action reads force from its own source")
    );
    document["procedures"][1]["steps"][0].drop_key("inputs");
    let table = at_quay(
        shelf,
        &publish(shelf, "book", &document, json!({})),
        json!({}),
        Dice::Own,
    );
    table.play("ada", "rest", &[]);
    assert_eq!(table.value("ada", "store"), 2);
}

#[test]
fn a_source_bound_to_the_sheet_keeps_its_read_timing_and_missing_rule() {
    let shelf = &Shelf::new();
    let mut document = book("resource.focus", json!({}));
    document["resources"][1]
        .update(json!({"sheet": {"field": "depth"}, "missing": "required", "read": "execution"}));
    // The sheet number called force is a decoy. The source is Focus, read from Depth.
    let scene = json!({
        "party": [
            {"id": "ada", "name": "Ada", "hp": 9, "fields": {"force": 9, "depth": 3}},
            {"id": "bo", "name": "Bo", "hp": 9, "fields": {"force": 9}}
        ]
    });
    let table = at_quay(
        shelf,
        &publish(shelf, "book", &document, json!({})),
        scene.clone(),
        Dice::Own,
    );
    table.play("ada", "push", &[]);
    assert_eq!(table.value("ada", "store"), 3);
    table.edit_card("ada", |card| card["fields"]["depth"] = json!(5));
    table.play("ada", "push", &[]);
    assert_eq!(table.value("ada", "store"), 8);
    let blocked = table.offer("bo", "push")["blocked"].clone();
    assert!(blocked.has("The sheet has no number for depth"));
    // The number stops only the actions that need it.
    assert_eq!(table.offer("bo", "rest")["blocked"], "");
    table.play("bo", "rest", &[]);
    assert!(!list(
        table.panel("bo")["resources"]
            .rows()
            .iter()
            .map(|row| &row["id"])
    )
    .has("focus"));
    // Only the player whose sheet it is learns that the number is missing.
    assert_eq!(table.offer("ada", "push")["blocked"], "");
    assert!(!text(table.panel("ada")).to_lowercase().contains("depth"));
    table.refuses(|| table.play("bo", "push", &[]));
}

#[test]
fn a_rehearsal_reads_the_chosen_source() {
    let mut document = book("resource.focus", json!({}));
    // An unfinished action elsewhere in the draft does not stop this one.
    document["procedures"].push(action(
        "later",
        &add(&json!({"ref": "input.force"})),
        json!({"inputs": [{"name": "force", "type": "number"}]}),
    ));
    let tried = call(
        "dispatch",
        json!([{"command": "sample", "document": document, "procedure": "push"}]),
    );
    assert_eq!(tried["result"]["changes"], json!(["Store · 0 → 2"]));
    let later = call(
        "dispatch",
        json!([{"command": "sample", "document": document, "procedure": "later"}]),
    );
    assert!(later.at("result").is_null());
    assert_eq!(
        later["diagnostics"][0]["path"],
        "procedures.later.inputs.force.source"
    );
}

#[test]
fn an_older_book_and_its_saved_table_keep_their_rule() {
    let shelf = &Shelf::new();
    let mut document = book("", json!({}));
    document.drop_key("binding_version");
    let before = document.clone();
    assert_eq!(call("lower", json!([document])), before);
    let table = at_quay(
        shelf,
        &publish(shelf, "book", &document, json!({})),
        json!({}),
        Dice::Own,
    );
    assert_eq!(
        table.campaign()["document"]["procedures"][0]["inputs"],
        before["procedures"][0]["inputs"]
    );
    table.play("ada", "push", &[]);
    assert_eq!(table.reopened().value("ada", "store"), 4);
    document["procedures"][0]["inputs"][0]["source"] = json!({"ref": "resource.focus"});
    assert!(
        list(diagnose(&document).rows().iter().map(|row| &row["message"]))
            .has("a chosen source needs binding version 2")
    );
}
