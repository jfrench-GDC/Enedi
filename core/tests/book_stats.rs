//! Playtests and Stats of the games that play by their rulebooks.
#![cfg(not(target_arch = "wasm32"))]

use std::path::PathBuf;

use enedi_core::native_host::NativeHost;
use enedi_core::scenario_seed::campaign_from_scenario;
use enedi_core::stats::query;
use enedi_core::store::Store;
use serde_json::{json, Value};

fn shipped() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/scenarios")
}

fn ask(db: &str, args: &[&str]) -> Value {
    let args: Vec<String> = args.iter().map(|word| word.to_string()).collect();
    query(db, shipped().to_str().unwrap(), &args)
        .expect("Stats answers")
        .expect("Stats knows the command")
}

#[test]
fn every_shipped_game_can_be_playtested_and_played_again() {
    let folder = std::env::temp_dir().join(format!("enedi-book-stats-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut games: Vec<PathBuf> = std::fs::read_dir(shipped())
        .unwrap()
        .map(|file| file.unwrap().path())
        .filter(|path| {
            // A file of journal pages beside them is no adventure.
            let adventure = |text: String| text.lines().any(|line| line.starts_with("party:"));
            std::fs::read_to_string(path).is_ok_and(adventure)
        })
        .filter(|path| {
            let only = std::env::var("ENEDI_ONLY").unwrap_or_default();
            path.to_string_lossy().contains(&only)
        })
        .collect();
    games.sort();
    assert!(!games.is_empty(), "{games:?}");
    std::thread::scope(|play| {
        for game in &games {
            let folder = &folder;
            play.spawn(move || playtest(folder, game));
        }
    });
    let _ = std::fs::remove_dir_all(&folder);
}

fn playtest(folder: &std::path::Path, game: &std::path::Path) {
    let name = game.file_stem().unwrap().to_str().unwrap();
    let db = folder.join(format!("{name}.sqlite"));
    let (db, game) = (db.to_str().unwrap(), game.to_str().unwrap());
    let batch = ask(
        db,
        &[
            "--cmd",
            "batch",
            "--scenario",
            game,
            "--n-det",
            "1",
            "--n-live",
            "1",
            "--step-cap",
            "60",
        ],
    );
    let run = &batch["runs"][0];
    let id = run["campaign_id"].as_str().unwrap();
    let again = ask(db, &["--cmd", "replay", "--campaign", id]);
    assert_eq!(again["ok"], json!(true), "{name}: {again}");
    let live = batch["runs"][1]["campaign_id"].as_str().unwrap();
    let live = ask(db, &["--cmd", "replay", "--campaign", live]);
    assert_eq!(live["reason"], "non_deterministic", "{name}");

    let told = ask(
        db,
        &["--cmd", "dossier", "--scenario", game, "--campaign", id],
    );
    let actions = told["actions"].as_array().unwrap();
    let refused = actions
        .iter()
        .filter(|row| row["ok"] == json!(false))
        .count();
    if std::env::var("ENEDI_SHOW").is_ok() {
        println!(
            "{name}: {run}\n  path {} refused {refused} rolls {}",
            told["path"],
            told["rolls"].as_array().unwrap().len()
        );
        for row in actions {
            println!("   {name} {} {}", row["spec"], row["error"]);
        }
    }
    // Whatever the desk lets a player press, the rules take.
    assert_eq!(refused, 0, "{name}: {actions:?}");
}

/// Play one command at a live table.
fn act(host: &NativeHost, op: &str, id: &str, mut command: Value) {
    command["id"] = json!(id);
    let done = host.request(json!({"op": op, "connection_id": "desk", "command": command}));
    let done = done.unwrap();
    assert_eq!(done["ok"], json!(true), "{done}");
}

#[test]
fn stats_tells_what_people_did_at_a_live_table() {
    let folder = std::env::temp_dir().join(format!("enedi-live-stats-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let db = folder.join("table.sqlite");
    let db = db.to_str().unwrap();
    let game = shipped().join("nightmare_dicebound.yaml");
    let campaign = campaign_from_scenario(&game, "minster-requiem").unwrap();
    let mut store = Store::open(db).unwrap();
    store.save_snapshot(&campaign).unwrap();
    drop(store);

    let host = NativeHost::open(db, "minster-requiem", campaign).unwrap();
    for ask in [
        json!({"op": "join", "connection_id": "desk", "claim_id": "desk"}),
        json!({"op": "claim", "connection_id": "desk", "claim_id": "desk", "seat": "pc"}),
    ] {
        assert_eq!(host.request(ask).unwrap()["ok"], json!(true));
    }
    act(
        &host,
        "scenario",
        "a",
        json!({"type": "choose_character", "mode": "written"}),
    );
    act(
        &host,
        "scenario",
        "b",
        json!({"type": "examine", "feature": "barrel"}),
    );
    act(
        &host,
        "submit",
        "c",
        json!({"type": "play", "schema": 1, "actor": "pc", "procedure": "round", "inputs": {}}),
    );

    let game = game.to_str().unwrap();
    let look = || {
        ask(
            db,
            &[
                "--cmd",
                "dossier",
                "--scenario",
                game,
                "--campaign",
                "minster-requiem",
            ],
        )
    };
    let told = look();
    assert_eq!(told["actions"].as_array().unwrap().len(), 3, "{told}");
    assert_eq!(told["header"]["play_source"], "human");
    assert!(!told["rolls"].as_array().unwrap().is_empty(), "{told}");
    let kinds = |told: &Value| -> Vec<String> {
        let rows = told["timeline"].as_array().unwrap().iter();
        let rows = rows.filter(|row| row["kind"] == "event");
        rows.map(|row| row["type"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(kinds(&told), ["examine", "play"]);

    // Looking again tells nothing twice, and play goes on where Stats left off.
    act(
        &host,
        "scenario",
        "d",
        json!({"type": "move", "location": "the-causeway"}),
    );
    look();
    let told = look();
    assert_eq!(kinds(&told), ["examine", "play", "move"]);
    assert_eq!(told["header"]["last_location"], "the-causeway");
    assert_eq!(told["path"][0]["id"], "the-causeway");
    let board = ask(db, &["--cmd", "dashboard", "--scenario", game]);
    assert_eq!(board["kpi"]["runs"], 1, "{board}");
    let _ = std::fs::remove_dir_all(&folder);
}
