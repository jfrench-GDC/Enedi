//! What a session that is watched says about each step.
use enedi_core::executor::{apply_command, resume};
use enedi_core::journeys;
use serde_json::{json, Value};

/// A branch leaves no line behind, so its note says what it read and which way it went.
#[test]
fn a_watched_step_says_what_it_read_and_what_it_changed() {
    let lit = burn(1);
    assert_eq!(note(&lit, "branch").unwrap()["met"], true, "{lit:#?}");
    assert_eq!(
        note(&lit, "branch").unwrap()["reads"][0]["name"],
        "resource.lamp"
    );
    assert_eq!(note(&lit, "branch").unwrap()["reads"][0]["value"], 2);
    let changes = &note(&lit, "adjust").unwrap()["changes"];
    assert_eq!(changes.as_array().unwrap().len(), 1);
    let dark = burn(3);
    assert_eq!(note(&dark, "branch").unwrap()["met"], false, "{dark:#?}");
    assert!(note(&dark, "adjust").is_none());
}

fn note<'a>(notes: &'a [Value], op: &str) -> Option<&'a Value> {
    notes.iter().find(|note| note["op"] == op)
}

/// The notes of a rule that burns oil if the lamp holds at least this much of its two.
fn burn(least: i64) -> Vec<Value> {
    let document = json!({"version": 1, "binding_version": 2, "revision": "one",
        "values": [], "tracks": [],
        "resources": [{"id": "lamp", "label": "Lamp", "min": 0, "max": 9, "initial": 2, "owner": "personal"}],
        "procedures": [{"id": "burn", "label": "Burn", "actor": "self", "player_action": true,
            "automation_level": "automated", "inputs": [], "outputs": [],
            "steps": [{"op": "branch", "when": {"calc": "gte", "of": [{"ref": "resource.lamp"}, {"lit": least}]},
                "then": [{"op": "adjust", "resource": "lamp", "amount": {"lit": -1}}], "else": []}]}]});
    let session = json!({"document": document, "seats": ["ada"], "watch": []});
    let command = json!({"schema": 1, "type": "play", "procedure": "burn", "actor": "ada",
        "inputs": {"actor": "ada"}, "facts": []});
    let body = apply_command(&session.to_string(), &command.to_string()).unwrap();
    let body: Value = serde_json::from_str(&body).unwrap();
    body["session"]["watch"].as_array().unwrap().clone()
}

/// The table after `act`, whose rule has these steps and may pay from three coins.
fn act(steps: Value) -> Value {
    let document = json!({"version": 1, "binding_version": 2, "revision": "one",
        "values": [], "tracks": [],
        "resources": [{"id": "coins", "label": "Coins", "min": 0, "max": 9, "initial": 3, "owner": "personal"}],
        "procedures": [{"id": "act", "label": "Act", "actor": "self", "player_action": true,
            "automation_level": "automated", "inputs": [], "outputs": [],
            "cost": [{"resource": "coins", "amount": 2}], "steps": steps}]});
    let session =
        json!({"document": document, "seats": ["ada"], "watch": [], "external_roller": true});
    let command = json!({"schema": 1, "type": "play", "procedure": "act", "actor": "ada",
        "inputs": {"actor": "ada"}, "facts": []});
    let body = apply_command(&session.to_string(), &command.to_string()).unwrap();
    serde_json::from_str(&body).unwrap()
}

/// A roll that stops for more dice is noted once, with every die.
#[test]
fn a_roll_that_waited_is_noted_with_all_its_faces() {
    let mut body = act(json!([
        {"op": "roll", "as": "pool", "count": {"lit": 1}, "sides": 6, "again": 6}
    ]));
    for face in [6, 6, 2] {
        assert_eq!(body["status"], "waiting_roll", "{body:#}");
        let given = json!({"faces": [face]}).to_string();
        let said = resume(&body["session"].to_string(), &given, false).unwrap();
        body = serde_json::from_str(&said).unwrap();
    }
    assert_eq!(body["status"], "completed", "{body:#}");
    let notes = body["session"]["watch"].as_array().unwrap();
    assert_eq!(notes.len(), 1, "{notes:#?}");
    assert_eq!(notes[0]["faces"], json!([6, 6, 2]));
}

/// A play that was cancelled while it waited leaves nothing for the next one.
#[test]
fn a_cancelled_wait_is_forgotten() {
    let first = act(json!([
        {"op": "adjust", "resource": "coins", "amount": {"lit": -1}},
        {"op": "wait", "kind": "before", "procedure": "act", "optional": true, "prompt": "Go on?"}
    ]));
    assert_eq!(first["status"], "waiting_reaction", "{first:#}");
    let waits = |body: &Value| {
        let notes = body["session"]["watch"].as_array().unwrap();
        notes.iter().filter(|note| !note["waits"].is_null()).count()
    };
    assert_eq!(waits(&first), 1);
    let send = |body: &Value, command: Value| -> Value {
        let said = apply_command(&body["session"].to_string(), &command.to_string()).unwrap();
        serde_json::from_str(&said).unwrap()
    };
    let gone = send(&first, json!({"schema": 1, "type": "cancel", "choice": {}}));
    assert_eq!(gone["status"], "cancelled", "{gone:#}");
    let after = send(&gone, json!({"schema": 1, "type": "end_turn"}));
    assert_eq!(waits(&after), 0, "{after:#}");
}

/// A refund marks the old payment and adds no change of its own.
#[test]
fn a_refund_is_noted_as_a_change() {
    let body = act(json!([{"op": "cancel", "refund": ["cost"], "stop": true}]));
    let notes = body["session"]["watch"].as_array().unwrap();
    let changes = &note(notes, "cancel").unwrap()["changes"];
    assert_eq!(changes[0]["key"][1], "coins", "{notes:#?}");
    assert_eq!(
        (&changes[0]["before"], &changes[0]["after"]),
        (&json!(1), &json!(3))
    );
}

fn shipped() -> Vec<(String, Value)> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../engine/rulesets");
    let mut out = Vec::new();
    for file in std::fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|kind| kind == "json") {
            let text = std::fs::read_to_string(&path).unwrap();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            out.push((name, serde_json::from_str(&text).unwrap()));
        }
    }
    out.sort_by(|one, two| one.0.cmp(&two.0));
    out
}

/// Every rule of every shipped game runs, and being watched changes
/// no result, no receipt and no save.
#[test]
fn watching_a_shipped_game_changes_nothing_it_does() {
    let (mut ran, mut noted) = (0, 0);
    for (game, book) in shipped() {
        let document = &book["procedures"];
        if !document["procedures"].is_array() {
            continue;
        }
        let document = journeys::expand(document).unwrap();
        for row in document["procedures"].as_array().unwrap() {
            let command = json!({"schema": 1, "type": "play", "procedure": row["id"], "actor": "ada",
                "inputs": {"actor": "ada"}, "facts": []});
            let session = json!({"document": document, "seats": ["ada"]});
            let mut watched = session.clone();
            watched["watch"] = json!([]);
            let play = |session: Value| {
                apply_command(&session.to_string(), &command.to_string())
                    .map(|body| serde_json::from_str::<Value>(&body).unwrap())
            };
            let plain = play(session);
            let mut seen = play(watched);
            if let Ok(body) = &mut seen {
                let notes = body["session"].as_object_mut().unwrap().remove("watch");
                noted += notes.unwrap().as_array().unwrap().len();
                ran += 1;
            }
            assert_eq!(plain, seen, "{game} {}", row["id"]);
        }
    }
    assert!(ran > 100 && noted > 200, "{ran} {noted}");
}
