//! What a session that is watched says about each step.
use enedi_core::executor::apply_command;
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
