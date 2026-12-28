//! The AI GM reads the live table, speaks only what every seat may hear, and
//! changes nothing the GM did not allow.

use enedi_core::gm_context::{context, prompt, proposal};
use enedi_core::scenario_play::{apply, begin, learn, start, Authority};
use serde_json::{json, Value};

fn table() -> Value {
    let scenario = json!({
        "id": "harbour",
        "title": "The Harbour",
        "description": "A quiet port.",
        "voice": "Dry and patient.",
        "locations": [
            {"id": "quay", "name": "The Quay", "description": "Wet boards.", "exits": ["vault"],
             "features": [
                {"id": "crate", "name": "A crate", "text": "It holds rope."},
                {"id": "hatch", "name": "A hatch", "text": "HATCH-TEXT", "hidden": true}
             ]},
            {"id": "vault", "name": "The Vault", "exits": ["quay"]}
        ],
        "npcs": [
            {"id": "mara", "name": "Mara", "location": "quay", "personality": "Curt.", "knowledge": ["The tide is late."]},
            {"id": "spy", "name": "Old Finch", "location": "quay", "hidden": true, "personality": "SPY-NOTE"}
        ],
        "items": [{"id": "ledger", "name": "A ledger", "at": "quay", "feature": "crate"}],
        "objectives": [
            {"name": "Get below", "description": "Find a way in."},
            {"name": "Name the smuggler", "description": "AIM-SMUGGLER", "requires_fact": "smuggler"}
        ],
        "party": [{"id": "ada", "name": "Ada"}, {"id": "bram", "name": "Bram"}]
    });
    let seats = vec!["ada".to_string(), "bram".to_string()];
    let mut campaign = json!({
        "title": "The Harbour",
        "current_location": "quay",
        "seats": seats,
        "facts": [
            {"id": "bell", "text": "The bell rang twice.", "known_by": ["ada", "bram"]},
            {"id": "tide", "text": "The tide turns at nine.", "known_by": ["ada"]},
            {"id": "smuggler", "text": "Mara runs the smugglers.", "kind": "gm_secret"}
        ],
        "progress": start(&scenario, &seats),
        "scenario": scenario
    });
    begin(&mut campaign);
    campaign
}

fn said(campaign: &Value, narration: &str) -> String {
    proposal(
        campaign,
        &json!({"narration": narration, "actions": [], "error": null}),
    )
    .narration
}

#[test]
fn the_prompt_holds_the_live_table_and_only_what_every_seat_may_hear() {
    let table = table();
    let sent = prompt(
        &table,
        &[
            json!({"text": "I wait."}),
            json!({"role": "gm", "text": "Rain falls. The Vault is east."}),
        ],
        "ada",
        "I greet Mara.",
    );
    let words = json!(sent.messages).to_string();
    for open in [
        "Wet boards.",
        "A crate",
        "Mara",
        "Curt.",
        "The tide is late.",
        "The bell rang twice.",
        "Find a way in.",
        "Dry and patient.",
    ] {
        assert!(words.contains(open), "missing {open}: {words}");
    }
    for hidden in [
        "The tide turns at nine",
        "runs the smugglers",
        "hatch",
        "HATCH-TEXT",
        "The Vault",
        "AIM-SMUGGLER",
        "Old Finch",
        "SPY-NOTE",
        "ledger",
    ] {
        assert!(!words.contains(hidden), "leaked {hidden}: {words}");
    }
    assert!(words.contains("2 facts that not every player has learned"));
    assert_eq!(
        sent.messages.last().unwrap()["content"],
        "Ada: I greet Mara."
    );
    assert_eq!(
        sent.messages[3],
        json!({"role": "assistant", "content": "Rain falls."})
    );
}

#[test]
fn play_changes_the_next_prompt() {
    let mut table = table();
    for seat in ["ada", "bram"] {
        table = apply(
            &table,
            &json!({"type": "examine", "feature": "crate"}),
            Authority::Seat(seat),
        )
        .unwrap();
        if seat == "ada" {
            assert!(
                !context(&table).contains("It holds rope."),
                "only one seat looked"
            );
        }
    }
    learn(&mut table, "bram", "tide");
    let now = context(&table);
    assert!(
        now.contains("It holds rope.") && now.contains("A ledger"),
        "{now}"
    );
    assert!(now.contains("The tide turns at nine."), "{now}");
}

#[test]
fn a_reply_cannot_name_what_is_still_hidden() {
    let table = table();
    assert_eq!(
        said(
            &table,
            "Mara nods. A hatch sits under the boards. The vault is below."
        ),
        "Mara nods."
    );
    assert_eq!(
        said(&table, "The tide turns at nine. Gulls cry."),
        "Gulls cry."
    );
    assert_eq!(said(&table, "Mara runs the smugglers."), "");
}

#[test]
fn a_model_proposes_only_what_the_gm_allowed_and_never_a_reveal() {
    let mut table = table();
    let reply = json!({
        "narration": "You set off.",
        "actions": [
            {"type": "move", "location": "vault"},
            {"type": "objective", "name": "Get below", "status": "complete"},
            {"type": "fact", "id": "smuggler", "to": "all"},
            {"type": "move", "location": "vault", "campaign": {"facts": []}},
            {"type": "damage", "target": "ada", "amount": 5}
        ],
        "error": null
    });
    let none = proposal(&table, &reply);
    assert_eq!((none.commands.len(), none.refused), (0, 5));
    assert!(json!(prompt(&table, &[], "ada", "Go.").messages)
        .to_string()
        .contains("Do not emit any action."));

    table = apply(
        &table,
        &json!({"op": "ai_permissions", "allow": ["move"]}),
        Authority::Gm,
    )
    .unwrap();
    let some = proposal(&table, &reply);
    assert_eq!(
        some.commands,
        vec![json!({"type": "move", "location": "vault", "by": "ai"})]
    );
    assert_eq!(some.refused, 4);
    let moved = apply(&table, &some.commands[0], Authority::Ai).unwrap();
    assert_eq!(moved["current_location"], "vault");
}

#[test]
fn a_provider_that_failed_or_was_cancelled_says_nothing_and_changes_nothing() {
    for error in ["cancelled", "provider failed"] {
        let out = proposal(
            &table(),
            &json!({"narration": "Half a line", "actions": [{"type": "move", "location": "vault"}], "error": error}),
        );
        assert_eq!(out.error.as_deref(), Some(error));
        assert!(out.narration.is_empty() && out.commands.is_empty());
    }
}
