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

/// An exploding roll that waits for an extra face still names every face it threw.
#[test]
fn a_resumed_exploding_roll_keeps_the_faces_thrown_before_the_wait() {
    let document = json!({"version": 1, "binding_version": 2, "revision": "one",
        "values": [], "tracks": [], "resources": [],
        "procedures": [{"id": "burst", "label": "Burst", "actor": "self", "player_action": true,
            "automation_level": "automated", "inputs": [], "outputs": [],
            "steps": [{"op": "roll", "as": "burst", "count": {"lit": 1}, "sides": 6, "explode": true}]}]});
    let session =
        json!({"document": document, "seats": ["ada"], "watch": [], "external_roller": true});
    let command = json!({"schema": 1, "type": "play", "procedure": "burst", "actor": "ada",
        "inputs": {"actor": "ada"}, "facts": []});
    let paused = apply_command(&session.to_string(), &command.to_string()).unwrap();
    let paused: Value = serde_json::from_str(&paused).unwrap();
    assert_eq!(paused["status"], "waiting_roll", "{paused:#?}");
    assert!(note(paused["session"]["watch"].as_array().unwrap(), "roll").is_none());
    let again = resume(&paused["session"].to_string(), r#"{"faces":[6]}"#, false).unwrap();
    let again: Value = serde_json::from_str(&again).unwrap();
    assert_eq!(again["status"], "waiting_roll", "{again:#?}");
    let done = resume(&again["session"].to_string(), r#"{"faces":[4]}"#, false).unwrap();
    let done: Value = serde_json::from_str(&done).unwrap();
    assert_eq!(done["status"], "completed", "{done:#?}");
    let notes = done["session"]["watch"].as_array().unwrap();
    assert!(
        notes.iter().all(|row| row.get("op").is_some()),
        "{notes:#?}"
    );
    let rolled = note(notes, "roll").expect("roll note");
    assert_eq!(rolled["faces"], json!([6, 4]), "{rolled:#?}");
    assert_eq!(rolled["made"]["faces"], json!([6, 4]), "{rolled:#?}");
}

/// A cancel that gives a staged change back says so on its note.
#[test]
fn a_refund_notes_the_change_it_put_back() {
    let document = json!({"version": 1, "binding_version": 2, "revision": "one",
    "values": [], "tracks": [],
    "resources": [{"id": "lamp", "label": "Lamp", "min": 0, "max": 9, "initial": 2, "owner": "personal"}],
    "procedures": [{"id": "refund", "label": "Refund", "actor": "self", "player_action": true,
        "automation_level": "automated", "inputs": [], "outputs": [],
        "steps": [
            {"op": "adjust", "resource": "lamp", "amount": {"lit": -1}},
            {"op": "cancel", "refund": ["staged"], "stop": true}
        ]}]});
    let session = json!({"document": document, "seats": ["ada"], "watch": []});
    let command = json!({"schema": 1, "type": "play", "procedure": "refund", "actor": "ada",
        "inputs": {"actor": "ada"}, "facts": []});
    let body = apply_command(&session.to_string(), &command.to_string()).unwrap();
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["status"], "cancelled", "{body:#?}");
    assert_eq!(body["values"]["[\"ada\", \"lamp\"]"], 2, "{body:#?}");
    let notes = body["session"]["watch"].as_array().unwrap();
    let spent = note(notes, "adjust").unwrap();
    assert_eq!(spent["changes"].as_array().unwrap().len(), 1, "{spent:#?}");
    let given = note(notes, "cancel").expect("cancel note");
    let changes = given["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 1, "{given:#?}");
    assert_eq!(changes[0]["refunded"], true, "{given:#?}");
    assert_eq!(changes[0]["before"], 2, "{given:#?}");
    assert_eq!(changes[0]["after"], 1, "{given:#?}");
}

/// A commit that only marks earlier rows still names those rows on its note.
#[test]
fn a_commit_notes_the_rows_it_marked() {
    let document = json!({"version": 1, "binding_version": 2, "revision": "one",
    "values": [], "tracks": [],
    "resources": [{"id": "lamp", "label": "Lamp", "min": 0, "max": 9, "initial": 2, "owner": "personal"}],
    "procedures": [{"id": "keep", "label": "Keep", "actor": "self", "player_action": true,
        "automation_level": "automated", "inputs": [], "outputs": [],
        "steps": [
            {"op": "adjust", "resource": "lamp", "amount": {"lit": -1}},
            {"op": "commit"}
        ]}]});
    let session = json!({"document": document, "seats": ["ada"], "watch": []});
    let command = json!({"schema": 1, "type": "play", "procedure": "keep", "actor": "ada",
        "inputs": {"actor": "ada"}, "facts": []});
    let body = apply_command(&session.to_string(), &command.to_string()).unwrap();
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["status"], "completed", "{body:#?}");
    let notes = body["session"]["watch"].as_array().unwrap();
    let kept = note(notes, "commit").expect("commit note");
    let changes = kept["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 1, "{kept:#?}");
    assert_eq!(changes[0]["committed"], true, "{kept:#?}");
}
