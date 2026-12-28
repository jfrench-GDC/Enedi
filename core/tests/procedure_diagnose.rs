use enedi_core::procedure_diagnose::diagnose;
use serde_json::json;

#[test]
fn a_missing_procedure_label_is_a_diagnose_fault() {
    let document = json!({
        "version": 1,
        "revision": "1",
        "procedures": [{
            "id": "save",
            "steps": [{"op": "commit"}]
        }]
    });
    let faults = diagnose(&document);
    assert!(
        faults
            .iter()
            .any(|row| row.message.contains("a procedure needs a label")),
        "{faults:?}"
    );
}

fn opposed_book() -> serde_json::Value {
    json!({
        "version": 1,
        "revision": "1",
        "zones": [{
            "id": "hand", "initial": [], "owner": "personal", "visibility": "owner",
            "opposed_icons": ["might"], "starts": {"mark": ["snare"]}
        }],
        "cards": [{"id": "snare", "label": "Snare", "icons": {"might": 1}}],
        "tracks": [{
            "id": "resolve", "min": 0, "max": 3, "initial": 2,
            "owner": "personal", "other_write": true
        }],
        "procedures": [{
            "id": "press", "label": "Press", "player_action": true, "target": "other_actor",
            "steps": [
                {"op": "compare", "as": "gap", "left": {"lit": 2},
                 "right": {"ref": "aim.zone.hand", "reading": "icons", "at": {"lit": "might"}}},
                {"op": "advance", "track": "resolve", "target": "other", "amount": {"lit": -1}}
            ]
        }]
    })
}

#[test]
fn an_opposed_pile_and_another_actors_track_are_runnable() {
    let faults = diagnose(&opposed_book());
    assert!(faults.is_empty(), "{faults:?}");
}

#[test]
fn an_opposed_pile_names_the_control_that_owns_the_fault() {
    let hand = "/zones/0";
    let action = "/procedures/0";
    for (at, value, message) in [
        (
            format!("{hand}/owner"),
            json!("shared"),
            "owner-visible personal pile",
        ),
        (
            format!("{hand}/visibility"),
            json!("public"),
            "owner-visible personal pile",
        ),
        (
            format!("{hand}/opposed_icons"),
            json!(["might", "might"]),
            "duplicate icon",
        ),
        (
            format!("{hand}/starts/mark"),
            json!(["snare", "two words"]),
            "short name",
        ),
        (
            "/tracks/0/owner".into(),
            json!("shared"),
            "this personal track",
        ),
        (
            "/tracks/0/other_write".into(),
            json!(false),
            "this personal track",
        ),
        (
            format!("{action}/target"),
            json!("party"),
            "another scene actor",
        ),
        (
            format!("{action}/player_action"),
            json!(false),
            "another scene actor",
        ),
        (
            format!("{action}/steps/0/right/reading"),
            json!("count"),
            "opposed pile reading",
        ),
        (
            format!("{action}/steps/0/right/at"),
            json!("might"),
            "name the opposed icon",
        ),
    ] {
        let mut book = opposed_book();
        *book.pointer_mut(&at).expect("a field in the book") = value;
        let faults = diagnose(&book);
        assert!(
            faults.iter().any(|row| row.message.contains(message)),
            "{at}: {faults:?}"
        );
    }
    let mut guarded = opposed_book();
    guarded["procedures"][0]["available"] = json!({"calc": "gt", "of": [
        {"ref": "aim.zone.hand", "reading": "icons", "at": {"lit": "might"}}, {"lit": 0}
    ]});
    let faults = diagnose(&guarded);
    assert!(
        faults
            .iter()
            .any(|row| row.message.contains("read when the action resolves")),
        "{faults:?}"
    );
}
