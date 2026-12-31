//! Live Frame, digest, personal draw, and lock recount on the seated route.
//!
//! Python and Rust must seal the same non-ASCII Frame. Draw, shuffle, and search
//! must use a personal pile stored as actor/zone. Propose, cite, revise, and
//! pulse close change the Frame, clear seals, and recount matching. Lock
//! recounts drift instead of trusting a stale shared total. A refused action
//! leaves state unchanged.

use serde_json::{json, Value};

use crate::books::*;
use crate::table::*;
use crate::written::*;

const ADA_ROLE: &str = "composer";
const BO_ROLE: &str = "scout";
const MAX_DRIFT: i64 = 3;

fn party() -> Value {
    json!([
        {
            "id": "ada",
            "name": "Ada",
            "hp": 10,
            "max_hp": 10,
            "role": ADA_ROLE,
            "attention": 5,
            "abilities": {"STR": 1}
        },
        {
            "id": "bo",
            "name": "Bo",
            "hp": 11,
            "max_hp": 11,
            "role": BO_ROLE,
            "attention": 5,
            "abilities": {"STR": 2}
        }
    ])
}

fn kept_in(result: &Value, resource: &str, actor: &str) -> Value {
    let values = &result["values"];
    let personal = format!("[\"{actor}\", \"{resource}\"]");
    if values.has(&personal) {
        return values[&personal].clone();
    }
    values[format!("[\"shared\", \"{resource}\"]")].clone()
}

fn personal_draw_document() -> Value {
    let mut draw = construct(
        "draw",
        "Draw",
        json!([{"op": "draw", "from": "stack", "to": "hand", "as": "drawn"}]),
        json!({}),
    );
    draw["player_action"] = json!(true);
    let mut shuffle = construct(
        "shuffle",
        "Shuffle",
        json!([{"op": "shuffle", "zone": "hand", "into": "hand"}]),
        json!({}),
    );
    shuffle["player_action"] = json!(true);
    let mut search = construct(
        "search",
        "Search",
        json!([{"op": "search", "zone": "stack", "card": "sounder", "as": "found"}]),
        json!({}),
    );
    search["player_action"] = json!(true);
    document(
        json!([draw, shuffle, search]),
        json!({
            "revision": "m2-personal-draw",
            "zones": [
                {
                    "id": "stack",
                    "initial": ["sounder", "lantern"],
                    "owner": "personal",
                    "visibility": "owner"
                },
                {"id": "hand", "initial": [], "owner": "personal", "visibility": "owner"}
            ],
            "cards": [
                {"id": "sounder", "label": "Sounder"},
                {"id": "lantern", "label": "Lantern"}
            ]
        }),
    )
}

#[test]
fn non_ascii_frame_digest_matches_the_utf8_payload() {
    let mut doc = quorum_seal_document(false);
    doc["cards"][0]["text"] = json!("Café holds");
    let digest = digest_of(&doc, &json!(["carrier"]));
    let sealed = run(&doc, "seal", json!({}), json!({"actor": "ada"}));
    assert_eq!(sealed["status"], "completed");
    assert_eq!(kept_in(&sealed, "sealed", "ada"), digest);
    assert_ne!(
        digest,
        digest_of(&quorum_seal_document(false), &json!(["carrier"]))
    );
}

#[test]
fn a_frame_card_with_no_metadata_counts_as_ungrounded() {
    let mut missing = quorum_drift_document(1, 0, MAX_DRIFT);
    missing["cards"] = json!([]);
    let drifted = run(&missing, "drift", json!({}), json!({"actor": "ada"}));
    assert_eq!(drifted["status"], "completed");
    assert_eq!(drifted["values"]["[\"shared\", \"drift\"]"], 1);
    assert_eq!(kept_in(&drifted, "drift_mark", "ada"), 1);

    let grounded = quorum_drift_document(0, 0, MAX_DRIFT);
    let held = run(&grounded, "drift", json!({}), json!({"actor": "ada"}));
    assert_eq!(held["status"], "completed");
    assert_eq!(held["values"]["[\"shared\", \"drift\"]"], 0);

    let mut win = quorum_win_document(json!({}));
    win["cards"] = json!([]);
    let mut runner = Runner::new(&win, json!({}));
    assert_eq!(
        runner.start("seal", json!({}), "ada")["status"],
        "completed"
    );
    assert_eq!(runner.start("seal", json!({}), "bo")["status"], "completed");
    let locked = runner.start("lock", json!({}), "ada");
    assert_eq!(locked["status"], "refused");
    assert_eq!(locked["reason"], "unavailable");
    assert_eq!(kept_in(&locked, "locked", "ada"), 0);
}

#[test]
fn personal_draw_shuffle_and_search_use_the_seat_pile() {
    let doc = personal_draw_document();
    let drawn = run(&doc, "draw", json!({}), json!({"actor": "ada"}));
    assert_eq!(drawn["status"], "completed");
    assert_eq!(drawn["zones"]["ada/hand"], json!(["sounder"]));
    assert_eq!(drawn["zones"]["hand"], json!(["sounder"]));
    assert!(!drawn["zones"].has("bo/hand"));

    let searched = run(&doc, "search", json!({}), json!({"actor": "ada"}));
    assert_eq!(searched["status"], "completed");
    assert_eq!(
        searched["zones"]["ada/stack"],
        json!(["sounder", "lantern"])
    );
    assert_eq!(
        searched["session"]["projection"][0]["locals_meta"]["found"]["value"],
        "sounder"
    );

    let mut held = doc.clone();
    held["zones"][0]["initial"] = json!([]);
    held["zones"][1]["initial"] = json!(["lantern", "sounder"]);
    let shuffled = run(&held, "shuffle", json!({}), json!({"actor": "ada"}));
    assert_eq!(shuffled["status"], "completed");
    assert_eq!(
        sorted(&shuffled["zones"]["ada/hand"]),
        json!(["lantern", "sounder"])
    );
    assert_eq!(
        sorted(&shuffled["zones"]["hand"]),
        json!(["lantern", "sounder"])
    );
}

fn open(shelf: &Shelf, campaign: &str, doc: &Value, ruleset: &str) -> Table {
    shelf.save(json!({
        "id": ruleset,
        "name": ruleset,
        "family": "blank",
        "procedures": doc,
        "procedures_intent": "replace"
    }));
    let scene = json!({
        "id": campaign,
        "title": "Beacon",
        "ruleset": ruleset,
        "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party()
    });
    shelf.table(&scene, campaign, 7, Dice::Faces(vec![]))
}

#[test]
fn rust_and_python_seal_the_same_non_ascii_digest() {
    let mut doc = quorum_seal_document(false);
    doc["cards"][0]["text"] = json!("Café holds");
    let digest = digest_of(&doc, &json!(["carrier"]));
    let python = run(&doc, "seal", json!({}), json!({"actor": "ada"}));
    let rust = run(&doc, "seal", json!({}), json!({"actor": "ada"}));
    assert_eq!(python["status"], "completed");
    assert_eq!(rust["status"], "completed");
    assert_eq!(kept_in(&python, "sealed", "ada"), digest);
    assert_eq!(kept_in(&rust, "sealed", "ada"), digest);

    let profile = json!({
        "id": "quorum-seal",
        "name": "Seal",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    });
    let host = compile_profile(&profile);
    assert!(host.on("ok"), "{}", host["diagnostics"]);
}

#[test]
fn rust_counts_a_frame_card_with_no_metadata_as_ungrounded() {
    let shelf = &Shelf::new();
    let mut missing = quorum_drift_document(1, 0, MAX_DRIFT);
    missing["cards"] = json!([]);
    let python = run(&missing, "drift", json!({}), json!({"actor": "ada"}));
    let rust = run(&missing, "drift", json!({}), json!({"actor": "ada"}));
    assert_eq!(python["status"], "completed");
    assert_eq!(rust["status"], "completed");
    assert_eq!(python["values"]["[\"shared\", \"drift\"]"], 1);
    assert_eq!(rust["values"]["[\"shared\", \"drift\"]"], 1);
    assert_eq!(kept_in(&rust, "drift_mark", "ada"), 1);

    let grounded = quorum_drift_document(0, 0, MAX_DRIFT);
    let held = run(&grounded, "drift", json!({}), json!({"actor": "ada"}));
    assert_eq!(held["status"], "completed");
    assert_eq!(held["values"]["[\"shared\", \"drift\"]"], 0);

    let mut win = quorum_win_document(json!({}));
    win["cards"] = json!([]);
    let engine = open(shelf, "quorum-win-missing-meta", &win, "quorum-win");
    let sealed_ada = engine.act("ada", "seal", json!({"command_id": "seal-ada-missing"}));
    assert_eq!(sealed_ada["outcome"]["id"], "resolved");
    let sealed_bo = engine.act("bo", "seal", json!({"command_id": "seal-bo-missing"}));
    assert_eq!(sealed_bo["outcome"]["id"], "resolved");
    let before = engine.game();
    let refused = denied(|| engine.act("ada", "lock", json!({"command_id": "lock-missing"})));
    assert!(refused.contains("Requirement not met"));
    assert_eq!(engine.game(), before);
    assert_eq!(engine.value("ada", "locked"), 0);
}

#[test]
fn rust_personal_draw_writes_the_seat_pile() {
    let doc = personal_draw_document();
    let rust = run(&doc, "draw", json!({}), json!({"actor": "ada"}));
    assert_eq!(rust["status"], "completed");
    assert_eq!(rust["zones"]["ada/hand"], json!(["sounder"]));
    assert_eq!(rust["zones"]["hand"], json!(["sounder"]));
    let searched = run(&doc, "search", json!({}), json!({"actor": "ada"}));
    assert_eq!(
        searched["zones"]["ada/stack"],
        json!(["sounder", "lantern"])
    );
    assert_eq!(
        searched["session"]["projection"][0]["locals_meta"]["found"]["value"],
        "sounder"
    );
    let mut held = doc.clone();
    held["zones"][0]["initial"] = json!([]);
    held["zones"][1]["initial"] = json!(["lantern", "sounder"]);
    let shuffled = run(&held, "shuffle", json!({}), json!({"actor": "ada"}));
    assert_eq!(
        sorted(&shuffled["zones"]["ada/hand"]),
        json!(["lantern", "sounder"])
    );
}

#[test]
fn a_frame_campaign_proposes_cites_and_pulses_on_rust() {
    let shelf = &Shelf::new();
    let engine = open(
        shelf,
        "quorum-frame-rust",
        &book("quorum_frame", json!({})),
        "quorum-frame",
    );
    let offer = by_id(&engine.panel("ada")["actions"], "propose").clone();
    assert!(offer.off("blocked"));
    let proposed = engine.act("ada", "propose", json!({"command_id": "propose-ada"}));
    assert_eq!(proposed["outcome"]["id"], "resolved");
    assert_eq!(engine.session()["zones"]["frame"], json!(["rumour"]));
    let cited = engine.act("ada", "cite", json!({"command_id": "cite-ada"}));
    assert_eq!(cited["outcome"]["id"], "resolved");
    assert_eq!(engine.value("ada", "drift"), 0);

    engine.act("ada", "seal", json!({"command_id": "seal-ada"}));
    engine.act("bo", "seal", json!({"command_id": "seal-bo"}));
    assert_eq!(engine.value("ada", "matching_seals"), 2);
    let revised = engine.act("ada", "revise", json!({"command_id": "revise-ada"}));
    assert_eq!(revised["outcome"]["id"], "resolved");
    assert_eq!(engine.value("ada", "sealed"), 0);
    assert_eq!(engine.value("bo", "sealed"), 0);
    assert_eq!(engine.value("ada", "matching_seals"), 0);

    engine.act("ada", "seal", json!({"command_id": "seal-ada-2"}));
    engine.act("bo", "seal", json!({"command_id": "seal-bo-2"}));
    let pulsed = engine.act("ada", "pulse", json!({"command_id": "pulse-ada"}));
    assert_eq!(pulsed["outcome"]["id"], "resolved");
    assert_eq!(engine.value("ada", "locked"), 1);
    assert_eq!(engine.value("ada", "won"), 1);
    assert_eq!(engine.value("bo", "locked"), 0);

    let before = engine.game();
    let refused = denied(|| {
        engine.act(
            "bo",
            "pulse",
            json!({"target": "ada", "command_id": "pulse-aimed"}),
        )
    });
    assert!(refused.to_lowercase().contains("yourself"));
    assert_eq!(engine.game(), before);

    engine.replays();

    let restored = engine.reopened();
    assert_eq!(restored.value("ada", "locked"), 1);
    assert_eq!(restored.value("bo", "locked"), 0);
}

#[test]
fn relay_frame_uses_the_same_authored_ops() {
    let mut doc = book("quorum_frame", json!({}));
    doc["revision"] = json!("m2-relay-frame");
    let host = compile_profile(&json!({
        "id": "relay-frame",
        "name": "Frame",
        "family": "blank",
        "sheet": "written",
        "runtime_status": "procedures",
        "built_in": false,
        "procedures": doc
    }));
    assert!(host.on("ok"), "{}", host["diagnostics"]);
    let rust = run(&doc, "propose", json!({}), json!({"actor": "ada"}));
    assert_eq!(rust["status"], "completed");
    assert_eq!(rust["zones"]["frame"], json!(["rumour"]));
}

#[test]
fn authored_frame_document_uses_renamed_move_labels() {
    let shipped = book("quorum_frame", json!({}));
    assert_eq!(
        list(
            json!(shipped["procedures"].rows()[..4])
                .rows()
                .iter()
                .map(|row| json!([row["id"], row["label"]]))
        ),
        json!([
            ["propose", "Propose"],
            ["cite", "Cite"],
            ["revise", "Revise"],
            ["seal", "Seal"]
        ])
    );
    let mut doc = book("quorum_frame", json!({}));
    for (at, (id, label)) in [
        ("lodge", "Lodge"),
        ("ground", "Ground"),
        ("rewrite", "Rewrite"),
        ("bind", "Bind"),
    ]
    .into_iter()
    .enumerate()
    {
        doc["procedures"][at].update(json!({"id": id, "label": label}));
    }
    assert_eq!(
        list(
            json!(doc["procedures"].rows()[..4])
                .rows()
                .iter()
                .map(|row| json!([row["id"], row["label"]]))
        ),
        json!([
            ["lodge", "Lodge"],
            ["ground", "Ground"],
            ["rewrite", "Rewrite"],
            ["bind", "Bind"]
        ])
    );
    let mut runner = Runner::new(&doc, json!({}));
    let proposed = runner.start("lodge", json!({}), "ada");
    assert_eq!(proposed["status"], "completed");
    assert_eq!(proposed["zones"]["frame"], json!(["rumour"]));
    let cited = runner.start("ground", json!({}), "ada");
    assert_eq!(cited["status"], "completed");
    let revised = runner.start("rewrite", json!({}), "ada");
    assert_eq!(revised["status"], "completed");
    let sealed = runner.start("bind", json!({}), "ada");
    assert_eq!(sealed["status"], "completed");
    assert!(
        denied(|| runner.start("propose", json!({}), "ada")).contains("missing reference propose")
    );
    let retrieve = book(
        "quorum_retrieve",
        json!({"move_id": "fetch", "label": "Fetch"}),
    );
    assert_eq!(retrieve["procedures"][0]["id"], "fetch");
    assert_eq!(retrieve["procedures"][0]["label"], "Fetch");
    let seal = book("quorum_seal", json!({"move_id": "bind", "label": "Bind"}));
    assert_eq!(seal["procedures"][0]["id"], "bind");
    assert_eq!(seal["procedures"][0]["label"], "Bind");
}

#[test]
fn lock_recounts_stale_drift_on_a_rust_campaign() {
    let shelf = &Shelf::new();
    let digest = digest_of(&quorum_win_document(json!({})), &json!(["carrier"]));
    let engine = open(
        shelf,
        "quorum-win-recount",
        &quorum_win_document(json!({"sealed": digest, "matching_seals": 2, "drift": MAX_DRIFT})),
        "quorum-win",
    );
    assert_eq!(engine.value("ada", "drift"), MAX_DRIFT);
    let locked = engine.act("ada", "lock", json!({"command_id": "lock-recount"}));
    assert_eq!(locked["outcome"]["id"], "resolved");
    assert_eq!(engine.value("ada", "drift"), 0);
    assert_eq!(engine.value("ada", "locked"), 1);
    assert_eq!(engine.value("bo", "locked"), 0);
}
