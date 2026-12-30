//! Every save form that Enedi has written, against every executor that such a
//! save can name. `docs/save-versions.md` is the same list in words.
//!
//! Each case opens and goes on, or is refused with a plain message and keeps
//! its file byte for byte. No case is given another executor.

use std::path::{Path, PathBuf};

use enedi_core::catalogue_play::live::{refuse_old, OLD_SAVE, UNKNOWN_SAVE};
use enedi_core::scenario_seed::campaign_from_scenario;
use enedi_core::store::Store;
use rusqlite::Connection;
use serde_json::{json, Value};

const TABLE: &str = "table";
const NEWEST: i32 = 4;

const GAME: &str = r#"
id: dock
title: Dock
starting_location: dock
locations: [{id: dock, name: Dock}]
party: [{id: ada}]
procedures:
- id: mark
  player_action: true
  steps: [{op: set, name: note, type: boolean, value: {lit: true}}]
"#;

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("enedi-versions-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join("dock.yaml"), GAME).unwrap();
    path
}

/// Each file in the folder with its bytes, so a refusal may not even add one.
fn files(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| (path.clone(), std::fs::read(&path).unwrap()))
        .collect();
    found.sort();
    found
}

/// A save of the game as the given file form held it.
fn save(folder: &Path, form: i32, state: &Value) -> String {
    let database = folder.join("t.sqlite").to_string_lossy().into_owned();
    let mut campaign = campaign_from_scenario(&folder.join("dock.yaml"), TABLE).unwrap();
    campaign["scenario_id"] = json!("dock");
    campaign["procedure_state"] = state.clone();
    let mut store = Store::open(&database).unwrap();
    store.save_snapshot(&campaign).unwrap();
    store.close().map_err(|err| err.1).unwrap();
    let conn = Connection::open(&database).unwrap();
    if form < 4 {
        conn.execute_batch("DROP TABLE session_host").unwrap();
    }
    if form < 3 {
        conn.execute_batch(
            "DROP INDEX IF EXISTS campaigns_stats; DROP INDEX IF EXISTS scenario_versions_stats;
             DROP INDEX IF EXISTS event_log_stats; DROP INDEX IF EXISTS roll_log_stats;",
        )
        .unwrap();
    }
    if form < 2 {
        // The first form said nothing about rules, dice or where a game came from.
        for column in [
            "play_source",
            "scenario_revision",
            "seed",
            "deterministic",
            "procedure_state",
            "roller_state",
            "runtime",
        ] {
            conn.execute_batch(&format!("ALTER TABLE campaigns DROP COLUMN {column}"))
                .unwrap();
        }
    }
    conn.pragma_update(None, "user_version", form).unwrap();
    conn.close().map_err(|err| err.1).unwrap();
    database
}

fn refused(folder: &Path, database: &str, why: &str, case: &str) {
    let before = files(folder);
    let said = refuse_old(&folder.join("dock.yaml"), database, TABLE);
    assert_eq!(said.unwrap_err(), why, "{case}");
    assert!(
        before == files(folder),
        "{case}: a refusal changed the save"
    );
}

/// R6. Rust is mandatory for every campaign.
#[test]
fn requirement_r6_each_save_form_opens_or_is_refused_by_the_executor_it_names() {
    let played = json!({"note": true});
    let named = [
        (json!({}), None),
        (json!({"executor": "rust", "values": played}), None),
        (json!({"executor": "python"}), Some(OLD_SAVE)),
        (
            json!({"executor": "python", "values": played}),
            Some(OLD_SAVE),
        ),
        // Played before saves named an executor, so the Python rules played it.
        (json!({"values": played}), Some(OLD_SAVE)),
        (json!({"pending": {"kind": "choice"}}), Some(OLD_SAVE)),
        (json!({"executor": "rust-9"}), Some(UNKNOWN_SAVE)),
    ];
    for form in 2..=NEWEST {
        for (state, why) in &named {
            let case = format!("form {form}, {state}");
            let folder = folder("named");
            let database = save(&folder, form, state);
            if let Some(why) = why {
                refused(&folder, &database, why, &case);
                continue;
            }
            refuse_old(&folder.join("dock.yaml"), &database, TABLE)
                .unwrap_or_else(|err| panic!("{case}: {err}"));
            let store = Store::open(&database).unwrap();
            assert_eq!(store.schema_version().unwrap(), NEWEST, "{case}");
            let kept = store.load_snapshot(TABLE).unwrap();
            assert_eq!(&kept["procedure_state"], state, "{case}: another executor");
        }
    }
}

/// These forms are older than the Rust rules, so only Python can have played them.
#[test]
fn requirement_r6_a_save_older_than_any_named_executor_is_refused() {
    for form in 0..2 {
        let folder = folder("unnamed");
        let database = save(&folder, form, &json!({}));
        refused(&folder, &database, OLD_SAVE, &format!("form {form}"));
    }
}

#[test]
fn a_save_from_a_newer_enedi_is_refused_in_plain_words() {
    let folder = folder("newer");
    let database = save(&folder, NEWEST + 1, &json!({"executor": "rust"}));
    refused(&folder, &database, UNKNOWN_SAVE, "a newer form");
}

/// A new form has to join the lists above before it can ship.
#[test]
fn the_newest_form_is_in_the_list() {
    let store = Store::open(":memory:").unwrap();
    assert_eq!(store.schema_version().unwrap(), NEWEST);
}
