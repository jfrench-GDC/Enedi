//! One authored scenario through rehearsal and the shared Rust command path.
//!
//! P1A-11. Rehearsal and live play agree on a guard, a nested call, an
//! interruption, a before window, and a progression. The same comparison covers
//! expiry, a grant, a cancellation, and the next offer. Live mutations are
//! `apply_command` on an isolated session. A refusal leaves that session's
//! balances unchanged.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

fn faces() -> Value {
    json!({"glance": [4], "search": [4]})
}

fn amount(result: &Value, owner: &str, name: &str) -> Value {
    kept_by(result, owner, name).clone()
}

/// The reaction scenario plus a before window, a spark grant, and an unrelated note.
fn rules_of() -> Value {
    let mut rules = read_json(&repository().join("core/tests/reaction_scenario.json"));
    rules["rules"]["resources"]
        .push(json!({"id": "spark", "owner": "ada", "min": 0, "max": 9, "initial": 0}));
    rules["rules"]["templates"][0]["abilities"]
        .push(json!({"id": "steady", "window": "before", "costs": [], "effects": []}));
    let steps = &mut rules["rules"]["procedures"][1]["steps"];
    steps.insert(
        2,
        json!({
            "op": "invoke",
            "ability": "lamp.template.brass.ability.steady",
            "window": "before"
        }),
    );
    steps.insert(
        5,
        json!({
            "op": "effect",
            "effect": {"op": "adjust", "account": "ada.resource.spark", "delta": {"literal": 1}}
        }),
    );
    rules["rules"]["procedures"].push(json!({
        "owner": "ada",
        "id": "note",
        "access": "player",
        "automation_level": "automated",
        "steps": [
            {
                "op": "check",
                "die": "ada.die.d6",
                "against": {"literal": 1},
                "capture": "note",
                "output": "kept"
            }
        ]
    }));
    rules["rules"]["actions"].push(json!({
        "id": "note",
        "owner": "ada",
        "procedure": "ada.procedure.note",
        "seat": "ada.seat.player"
    }));
    rules.clone()
}

/// The procedure document for the same guard, call, window, interruption, and grant.
fn live_document() -> Value {
    let glance = construct(
        "glance",
        "Glance",
        json!([
            {
                "op": "roll",
                "as": "glance",
                "count": {"lit": 1},
                "sides": 6,
                "mode": "sum",
                "against": {"lit": 4}
            },
            {
                "op": "set",
                "name": "seen",
                "type": "boolean",
                "value": {
                    "calc": "gte",
                    "of": [{"read": "glance", "reading": "margin"}, {"lit": 0}]
                }
            }
        ]),
        json!({"outputs": [{"name": "seen", "type": "boolean"}]}),
    );
    let steady = construct(
        "steady",
        "Steady",
        json!([{"op": "set", "name": "steady", "type": "boolean", "value": {"lit": true}}]),
        json!({}),
    );
    let brace = construct(
        "brace",
        "Brace",
        json!([{"op": "adjust", "track": "light", "amount": {"lit": 1}}]),
        json!({"cost": [{"resource": "oil", "amount": 1}]}),
    );
    let mut search = construct(
        "search",
        "Search",
        json!([
            {"op": "call", "procedure": "glance", "as": "glance"},
            {
                "op": "roll",
                "as": "search",
                "count": {"lit": 1},
                "sides": 6,
                "mode": "sum",
                "against": {"lit": 5}
            },
            {
                "op": "set",
                "name": "found",
                "type": "boolean",
                "value": {
                    "calc": "gte",
                    "of": [{"read": "search", "reading": "margin"}, {"lit": 0}]
                }
            },
            {
                "op": "wait",
                "kind": "before",
                "procedure": "steady",
                "optional": true,
                "prompt": "Play before this step or pass."
            },
            {
                "op": "wait",
                "kind": "reaction",
                "procedure": "brace",
                "optional": true,
                "prompt": "Play a reaction or pass."
            },
            {"op": "condition", "id": "wet", "duration": {"turns": 1}},
            {"op": "adjust", "resource": "spark", "amount": {"lit": 1}},
            {"op": "advance", "track": "tide", "amount": {"lit": 1}}
        ]),
        json!({
            "outputs": [{"name": "found", "type": "boolean"}],
            "available": {"calc": "gte", "of": [{"ref": "resource.oil"}, {"lit": 0}]}
        }),
    );
    search["player_action"] = json!(true);
    search["automation_level"] = json!("automated");
    let mut sealed = construct(
        "sealed",
        "Sealed",
        json!([{"op": "adjust", "resource": "oil", "amount": {"lit": -1}}]),
        json!({
            "cost": [{"resource": "oil", "amount": 1}],
            "available": {"calc": "gte", "of": [{"ref": "resource.oil"}, {"lit": 3}]}
        }),
    );
    sealed["player_action"] = json!(true);
    sealed["automation_level"] = json!("automated");
    let mut note = construct(
        "note",
        "Note",
        json!([
            {"op": "roll", "as": "note", "count": {"lit": 1}, "sides": 6, "against": {"lit": 1}}
        ]),
        json!({}),
    );
    note["player_action"] = json!(true);
    note["automation_level"] = json!("automated");
    document(
        json!([glance, steady, brace, search, sealed, note]),
        json!({
            "revision": "command-path",
            "resources": [
                {
                    "id": "oil",
                    "label": "Oil",
                    "min": 0,
                    "max": 9,
                    "initial": 2,
                    "owner": "personal"
                },
                {
                    "id": "spark",
                    "label": "Spark",
                    "min": 0,
                    "max": 9,
                    "initial": 0,
                    "owner": "personal"
                },
                {
                    "id": "mark",
                    "label": "Mark",
                    "min": 0,
                    "max": 9,
                    "initial": 7,
                    "owner": "shared"
                }
            ],
            "tracks": [
                {"id": "light", "label": "Light", "min": 0, "max": 6, "initial": 1},
                {"id": "tide", "label": "Tide", "min": 0, "max": 4, "initial": 0}
            ]
        }),
    )
}

/// A live table already holds the shared pools and tracks.
///
/// Personal oil and spark appear when the acting seat opens a procedure.
fn session_of(doc: &Value) -> Value {
    json!({
        "document": doc,
        "force": faces(),
        "values": {
            (cell("shared", "mark")): 7,
            (cell("track", "light")): 1,
            (cell("track", "tide")): 0
        }
    })
}

fn play(session: &Value, procedure: &str, actor: &str) -> Value {
    call(
        "apply_command",
        json!([
            session,
            {"schema": 1, "type": "play", "procedure": procedure, "actor": actor, "inputs": {}}
        ]),
    )
}

fn answer(session: &Value, choice: &Value, actor: &str) -> Value {
    let choice = merged(json!({"actor": actor}), choice);
    call(
        "apply_command",
        json!([session, {"schema": 1, "type": "answer", "actor": actor, "choice": choice}]),
    )
}

fn cancel(session: &Value, actor: &str) -> Value {
    call(
        "apply_command",
        json!([session, {"schema": 1, "type": "cancel", "actor": actor}]),
    )
}

fn end_turn(session: &Value) -> Value {
    call(
        "apply_command",
        json!([session, {"schema": 1, "type": "end_turn"}]),
    )
}

fn rehearse(rules: &Value, commands: &Value) -> Value {
    call(
        "rehearse",
        json!([rules, {"seed": 1, "commands": commands}]),
    )
}

fn balances_of(receipt: &Value) -> Value {
    receipt["state"]["balances"].clone()
}

fn wet(result: &Value) -> Value {
    list(
        result["conditions"]
            .or(json!([]))
            .rows()
            .iter()
            .map(|row| &row["id"]),
    )
}

fn offer_view(doc: &Value, values: &Value) -> Value {
    json!({
        "actor": "ada",
        "kind": "pc",
        "present": true,
        "alive": true,
        "ended": false,
        "pending": null,
        "procedures": doc["procedures"],
        "resources": object(doc["resources"].rows().iter().map(|row| (text(&row["id"]), row.clone()))),
        "tracks": object(doc["tracks"].rows().iter().map(|row| (text(&row["id"]), row.clone()))),
        "zones": {},
        "values": values,
        "known_facts": [],
        "scenario_facts": [],
        "done_procs": [],
        "profile": {}
    })
}

fn blocked_map(doc: &Value, values: &Value) -> Value {
    let projected = call("offers", json!([offer_view(doc, values)]));
    object(
        projected["actions"]
            .rows()
            .iter()
            .map(|row| (text(&row["id"]), row["blocked"].clone())),
    )
}

fn values_from_rehearsal(balances: &Value) -> Value {
    json!({
        (cell("ada", "oil")): balances["ada.resource.oil"],
        (cell("ada", "spark")): balances["ada.resource.spark"],
        (cell("shared", "mark")): balances["table.resource.mark"],
        (cell("track", "light")): balances["ada.track.light"],
        (cell("track", "tide")): balances["ada.track.tide"]
    })
}

/// P1A-11. One scenario, two runners, the same mechanical result.
///
/// The guard refuses Sealed. Search calls Glance, pauses on a before
/// window, then pauses on the Brace interruption. Playing Brace spends
/// oil and raises the light. Finishing grants a spark and advances the
/// tide. Ending the turn expires Wet. Cancelling the before window keeps
/// the opening balances. The next offer is read from each result.
#[test]
fn rehearsal_and_live_play_agree_on_guard_call_interrupt_timing_and_progression() {
    let rules = rules_of();
    let doc = live_document();
    let played = rehearse(
        &rules,
        &json!([
            {
                "kind": "play",
                "seat": "ada.seat.player",
                "action": "ada.action.search",
                "positions": [4, 4]
            },
            {"kind": "answer", "seat": "ada.seat.player", "ticket": 1, "option": "play"},
            {"kind": "answer", "seat": "ada.seat.player", "ticket": 2, "option": "play"},
            {"kind": "end_turn"}
        ]),
    );
    let found = played["receipts"].clone();
    assert_eq!(found[0]["pending"]["window"], "before");
    assert_eq!(
        found[0]["pending"]["ability"],
        "lamp.template.brass.ability.steady"
    );
    assert_eq!(balances_of(&found[0])["ada.resource.oil"], 2);
    assert_eq!(balances_of(&found[0])["ada.resource.spark"], 0);
    assert_eq!(balances_of(&found[0])["ada.track.tide"], 0);
    assert!(!found[0]["state"]["conditions"].has("ada.condition.wet"));
    assert_eq!(found[1]["pending"]["window"], "reaction");
    assert_eq!(
        found[1]["pending"]["ability"],
        "lamp.template.brass.ability.brace"
    );
    assert_eq!(balances_of(&found[1])["ada.resource.oil"], 2);
    assert_eq!(balances_of(&found[1])["ada.resource.spark"], 0);
    assert!(found[2].on("accepted"), "{}", found[2]["reason"]);
    assert_eq!(found[2]["outputs"], json!({"found": false}));
    assert_eq!(found[2]["captures"]["inner"]["readings"]["margin"], 0);
    assert_eq!(found[2]["captures"]["outer"]["readings"]["margin"], -1);
    assert_eq!(balances_of(&found[2])["ada.resource.oil"], 1);
    assert_eq!(balances_of(&found[2])["ada.resource.spark"], 1);
    assert_eq!(balances_of(&found[2])["ada.track.light"], 2);
    assert_eq!(balances_of(&found[2])["ada.track.tide"], 1);
    assert_eq!(balances_of(&found[2])["table.resource.mark"], 7);
    assert_eq!(balances_of(&found[2])["bo.resource.oil"], 2);
    assert_eq!(found[2]["state"]["conditions"]["ada.condition.wet"], 1);
    assert!(!found[3]["state"]["conditions"].has("ada.condition.wet"));
    assert_eq!(balances_of(&found[3])["ada.resource.spark"], 1);
    assert_eq!(balances_of(&found[3])["ada.track.tide"], 1);
    assert_eq!(balances_of(&found[3])["table.resource.mark"], 7);

    let cancelled = rehearse(
        &rules,
        &json!([
            {
                "kind": "play",
                "seat": "ada.seat.player",
                "action": "ada.action.search",
                "positions": [4, 4]
            },
            {"kind": "cancel", "seat": "ada.seat.player", "ticket": 1}
        ]),
    );
    assert_eq!(cancelled["receipts"][1]["reason"], "Cancelled");
    assert!(cancelled["receipts"][1]["pending"].is_null());
    assert_eq!(
        balances_of(&cancelled["receipts"][1])["ada.resource.oil"],
        2
    );
    assert_eq!(
        balances_of(&cancelled["receipts"][1])["ada.resource.spark"],
        0
    );
    assert_eq!(balances_of(&cancelled["receipts"][1])["ada.track.tide"], 0);
    assert!(!cancelled["receipts"][1]["state"]["conditions"].has("ada.condition.wet"));

    let paused = play(&session_of(&doc), "search", "ada");
    assert_eq!(paused["status"], "waiting_reaction");
    assert_eq!(paused["waiting"]["window"], "before");
    assert_eq!(paused["waiting"]["procedure"], "steady");
    assert_eq!(
        amount(&paused, "ada", "oil"),
        balances_of(&found[0])["ada.resource.oil"]
    );
    assert_eq!(amount(&paused, "ada", "spark"), 0);
    assert_eq!(amount(&paused, "track", "light"), 1);
    assert_eq!(amount(&paused, "track", "tide"), 0);
    assert_eq!(amount(&paused, "shared", "mark"), 7);
    assert_eq!(wet(&paused), json!([]));
    let held = paused["session"].clone();
    let wrong = denied(|| answer(&paused["session"], &json!({"option": "play"}), "bo"));
    assert_eq!(wrong, "Wrong seat");
    assert_eq!(paused["session"], held);

    let interrupted = answer(&paused["session"], &json!({"option": "play"}), "ada");
    assert_eq!(interrupted["status"], "waiting_reaction");
    assert_eq!(interrupted["waiting"]["procedure"], "brace");
    assert!(interrupted["waiting"]["window"].is_null());
    assert_eq!(amount(&interrupted, "ada", "oil"), 2);
    assert_eq!(amount(&interrupted, "ada", "spark"), 0);
    assert_eq!(amount(&interrupted, "track", "tide"), 0);

    let finished = answer(
        &interrupted["session"],
        &json!({"reaction": "brace"}),
        "ada",
    );
    assert_eq!(finished["status"], "completed");
    assert_eq!(finished["outputs"], found[2]["outputs"]);
    assert_eq!(finished["captures"]["glance"]["readings"]["margin"], 0);
    assert_eq!(finished["captures"]["search"]["readings"]["margin"], -1);
    assert_eq!(
        finished["captures"]["glance"]["readings"]["margin"],
        found[2]["captures"]["inner"]["readings"]["margin"]
    );
    assert_eq!(
        finished["captures"]["search"]["readings"]["margin"],
        found[2]["captures"]["outer"]["readings"]["margin"]
    );
    assert_eq!(
        amount(&finished, "ada", "oil"),
        balances_of(&found[2])["ada.resource.oil"]
    );
    assert_eq!(
        amount(&finished, "ada", "spark"),
        balances_of(&found[2])["ada.resource.spark"]
    );
    assert_eq!(
        amount(&finished, "track", "light"),
        balances_of(&found[2])["ada.track.light"]
    );
    assert_eq!(
        amount(&finished, "track", "tide"),
        balances_of(&found[2])["ada.track.tide"]
    );
    assert_eq!(
        amount(&finished, "shared", "mark"),
        balances_of(&found[2])["table.resource.mark"]
    );
    assert_eq!(wet(&finished), json!(["wet"]));

    let later = end_turn(&finished["session"]);
    assert_eq!(wet(&later), json!([]));
    assert_eq!(
        amount(&later, "ada", "oil"),
        balances_of(&found[3])["ada.resource.oil"]
    );
    assert_eq!(
        amount(&later, "ada", "spark"),
        balances_of(&found[3])["ada.resource.spark"]
    );
    assert_eq!(
        amount(&later, "track", "light"),
        balances_of(&found[3])["ada.track.light"]
    );
    assert_eq!(
        amount(&later, "track", "tide"),
        balances_of(&found[3])["ada.track.tide"]
    );
    assert_eq!(amount(&later, "shared", "mark"), 7);
    let live_offers = blocked_map(&doc, &later["values"]);
    let rehearsed_offers = blocked_map(&doc, &values_from_rehearsal(&balances_of(&found[3])));
    assert_eq!(live_offers, rehearsed_offers);
    assert_eq!(live_offers["note"], "");
    assert_eq!(live_offers["search"], "");
    assert_eq!(live_offers["sealed"], "Requirement not met");
    assert_eq!(live_offers["end-turn"], "");

    let abandoned = cancel(&paused["session"], "ada");
    assert_eq!(abandoned["status"], "cancelled");
    assert_eq!(abandoned["reason"], "Cancelled");
    assert!(abandoned.at("waiting").is_null());
    assert_eq!(amount(&abandoned, "ada", "oil"), 2);
    assert_eq!(amount(&abandoned, "ada", "spark"), 0);
    assert_eq!(amount(&abandoned, "track", "light"), 1);
    assert_eq!(amount(&abandoned, "track", "tide"), 0);
    assert_eq!(wet(&abandoned), json!([]));
    assert_eq!(abandoned["outputs"], json!({}));
}

/// P1A-11 negative control. Sealed is refused in rehearsal and live play.
///
/// Note stays available. Oil, spark, the tide, and the shared mark stay
/// where they started.
#[test]
fn a_refused_guard_leaves_state_and_keeps_an_unrelated_offer() {
    let rules = rules_of();
    let refused = rehearse(
        &rules,
        &json!([{"kind": "play", "seat": "ada.seat.player", "action": "ada.action.sealed"}]),
    )["receipts"][0]
        .clone();
    assert!(refused.off("accepted"));
    assert_eq!(refused["reason"], "Requirement not met");
    assert_eq!(balances_of(&refused)["ada.resource.oil"], 2);
    assert_eq!(balances_of(&refused)["ada.resource.spark"], 0);
    assert_eq!(balances_of(&refused)["ada.track.tide"], 0);
    assert_eq!(balances_of(&refused)["ada.track.light"], 1);
    assert_eq!(balances_of(&refused)["table.resource.mark"], 7);
    assert_eq!(balances_of(&refused)["bo.resource.oil"], 2);
    assert_eq!(refused["outputs"], json!({}));

    let doc = live_document();
    let before = blocked_map(&doc, &values_from_rehearsal(&balances_of(&refused)));
    let played = play(&session_of(&doc), "sealed", "ada");
    assert_eq!(played["status"], "refused");
    assert_eq!(
        amount(&played, "ada", "oil"),
        balances_of(&refused)["ada.resource.oil"]
    );
    assert_eq!(amount(&played, "ada", "spark"), 0);
    assert_eq!(amount(&played, "track", "light"), 1);
    assert_eq!(amount(&played, "track", "tide"), 0);
    assert_eq!(amount(&played, "shared", "mark"), 7);
    assert_eq!(wet(&played), json!([]));
    assert_eq!(played["outputs"], json!({}));
    let after = blocked_map(&doc, &played["values"]);
    assert_eq!(after["sealed"], "Requirement not met");
    assert_eq!(after["note"], "");
    assert_eq!(after["search"], "");
    assert_eq!(after["note"], before["note"]);
    assert_eq!(after["sealed"], before["sealed"]);
    assert_eq!(after["search"], before["search"]);
}

/// Requirement 25. Compiler, evaluator, executor, projection, and replay are separate calls.
///
/// Compiling the scenario does not play it. Evaluating the sealed guard
/// does not project offers or write a log. Executing writes the command
/// log. Offers are read from the resulting state. Replay reads that log
/// and does not take a state the test assembled. A Search, its timing
/// window, and Brace are replayed in that order from the opening session.
/// A changed Brace event is a divergence.
#[test]
fn compile_evaluate_execute_project_and_replay_stay_separate() {
    let rules = rules_of();
    let report = call("author", json!([rules]));
    assert_eq!(report["diagnostics"], json!([]));
    assert!(report["index"].has("ada.procedure.sealed"));
    assert!(report["index"].has("ada.procedure.glance"));
    assert!(!report.has("receipts"));
    assert!(!report.has("status"));
    assert!(!report.has("command_log"));
    assert!(report["plan"].is_object());

    let doc = live_document();
    let session = session_of(&doc);
    let guard = call("evaluate", json!([session, "sealed", "ada"]));
    assert!(guard.off("ok"));
    assert_eq!(guard["reason"], "unavailable");
    assert!(!guard.has("command_log"));
    assert!(!guard.has("receipts"));
    assert!(!guard.has("actions"));
    assert!(!guard.has("status"));

    let played = call(
        "apply_command",
        json!([
            session,
            {
                "schema": 1,
                "id": "sealed-1",
                "type": "play",
                "procedure": "sealed",
                "actor": "ada",
                "inputs": {}
            }
        ]),
    );
    assert_eq!(played["status"], "refused");
    assert!(!played.has("divergences"));
    assert!(!played.has("actions"));
    assert_eq!(amount(&played, "ada", "oil"), 2);
    assert!(played["command_log"].has("sealed-1"));
    assert_eq!(played["command_log"]["sealed-1"]["status"], "refused");

    let projected = blocked_map(&doc, &played["values"]);
    assert_eq!(projected["sealed"], "Requirement not met");
    assert_eq!(projected["note"], "");
    assert!(!projected.has("status"));

    let close = call("replay_logged", json!([session, played["command_log"]]));
    assert!(close.on("ok"), "{}", close);
    assert_eq!(close["divergences"], json!([]));

    let search = call(
        "apply_command",
        json!([
            session,
            {
                "schema": 1,
                "id": "search-1",
                "type": "play",
                "procedure": "search",
                "actor": "ada",
                "inputs": {}
            }
        ]),
    );
    assert_eq!(search["status"], "waiting_reaction");
    let mut window_session = search["session"].clone();
    window_session["command_log"] = search["command_log"].clone();
    let window = call(
        "apply_command",
        json!([
            window_session,
            {
                "schema": 1,
                "id": "window-1",
                "type": "answer",
                "actor": "ada",
                "choice": {"option": "play", "actor": "ada"}
            }
        ]),
    );
    assert_eq!(window["status"], "waiting_reaction");
    assert_eq!(window["waiting"]["procedure"], "brace");
    let mut brace_session = window["session"].clone();
    brace_session["command_log"] = window["command_log"].clone();
    let brace = call(
        "apply_command",
        json!([
            brace_session,
            {
                "schema": 1,
                "id": "brace-1",
                "type": "answer",
                "actor": "ada",
                "choice": {"reaction": "brace", "actor": "ada"}
            }
        ]),
    );
    assert_eq!(brace["status"], "completed");
    let chain = call("replay_logged", json!([session, brace["command_log"]]));
    assert!(chain.on("ok"), "{}", chain);
    assert_eq!(chain["divergences"], json!([]));
    let mut tampered = brace["command_log"].clone();
    tampered["brace-1"]["events"].push(json!({"id": "invented"}));
    let caught = call("replay_logged", json!([session, tampered]));
    assert!(caught.off("ok"));
    assert!(caught["divergences"].has(json!({"id": "brace-1", "note": "events diverged"})));

    // A live table plays the same three commands again from its opening.
    let table = one_room(
        &doc,
        "command-path",
        json!([{"id": "ada", "name": "Ada", "hp": 10}]),
        Dice::Faces(vec![4, 4]),
    );
    table.play("ada", "search", &["Play", "Brace"]);
    assert_eq!(table.session()["conditions"][0]["id"], "wet");
    table.replays();
}

/// Requirement 29. One command path gives the index, the offer, and the status.
///
/// What the rules say of an action is what its seat is shown, and a press
/// that the offer rules out changes nothing.
#[test]
fn this_path_reads_the_rust_index_availability_and_status() {
    let report = call("author", json!([rules_of()]));
    assert!(report["index"]["ada.procedure.search"].has("/rules/procedures"));
    assert!(report["index"]["ada.procedure.sealed"].has("/rules/procedures"));
    let doc = live_document();
    let refused = play(&session_of(&doc), "sealed", "ada");
    assert_eq!(refused["status"], "refused");
    assert_eq!(amount(&refused, "ada", "oil"), 2);
    let projected = blocked_map(&doc, &refused["values"]);
    assert_eq!(projected["sealed"], "Requirement not met");
    assert_eq!(projected["note"], "");

    let table = one_room(
        &doc,
        "command-path",
        json!([{"id": "ada", "name": "Ada", "hp": 10}]),
        Dice::Faces(vec![4, 4]),
    );
    assert_eq!(table.offers("ada"), projected);
    let before = table.game();
    let said = denied(|| table.act("ada", "sealed", json!({})));
    assert_eq!(said, projected["sealed"]);
    assert_eq!(table.game(), before);
    assert_eq!(
        table.act("ada", "search", json!({}))["outcome"]["id"],
        "waiting"
    );
    assert_eq!(
        list(
            table.panel("ada")["actions"]
                .rows()
                .iter()
                .filter(|row| row.off("blocked"))
                .map(|row| &row["label"])
        ),
        json!(["Play", "Pass"])
    );
    assert_eq!(table.session()["pause"]["window"], "before");
}
