//! A save that only the Python rules could go on with is refused, and its file is
//! left as it was.

use std::path::{Path, PathBuf};

use enedi_core::catalogue_play::live::{
    refuse_old, Answer, LiveTable, Opening, Stop, OLD_SAVE, UNKNOWN_SAVE,
};
use enedi_core::native_host::NativeHost;
use enedi_core::scenario_seed::campaign_from_scenario;
use enedi_core::store::Store;
use serde_json::{json, Value};

const TABLE: &str = "ember-hollow";

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("enedi-old-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

/// Ember Hollow as it was before it played from its own rulebook.
fn shipped() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../engine/tests/python_games/scenarios/ember_hollow.yaml")
}

fn rebuilt() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/scenarios/ember_hollow.yaml")
}

/// The save of a shipped game from before it was rebuilt is not passed over in silence.
#[test]
fn a_game_begun_before_its_rulebook_is_refused_until_a_new_one_starts() {
    let folder = folder("rebuilt");
    let database = folder.join("t.sqlite").to_string_lossy().into_owned();
    refuse_old(&rebuilt(), &database, TABLE).unwrap();
    open(&database, false).unwrap();
    let before = files(&folder);
    assert_eq!(
        refuse_old(&rebuilt(), &database, TABLE).unwrap_err(),
        OLD_SAVE
    );
    assert!(before == files(&folder), "a refusal changed the save");

    let new = campaign_from_scenario(&rebuilt(), TABLE).unwrap();
    NativeHost::open(&database, TABLE, new).unwrap();
    refuse_old(&rebuilt(), &database, TABLE).unwrap();
}

fn written(folder: &Path) -> PathBuf {
    let path = folder.join("dock.yaml");
    let text = "id: dock\ntitle: Dock\nstarting_location: dock\nlocations:\n- id: dock\n  name: Dock\nparty:\n- id: ada\nprocedures:\n- id: mark\n  player_action: true\n  steps:\n  - op: set\n    name: note\n    type: boolean\n    value: {lit: true}\n";
    std::fs::write(&path, text).unwrap();
    path
}

fn open(database: &str, fresh: bool) -> Result<(), String> {
    let table = LiveTable::open(&Opening {
        scenario: &shipped(),
        database,
        table: TABLE,
        fresh,
        seed: Some("5"),
        ai: None,
    });
    table.map(drop).map_err(String::from)
}

/// Play nothing, then change the saved campaign as an older version left it.
fn saved_with(database: &str, change: impl FnOnce(&mut Value)) {
    open(database, false).unwrap();
    let mut store = Store::open(&format!("{database}.catalog.sqlite")).unwrap();
    let id = store.campaign_head(TABLE, TABLE).unwrap().unwrap();
    let mut campaign = store.load_snapshot(&id).unwrap();
    change(&mut campaign);
    store.save_snapshot(&campaign).unwrap();
    store.close().map_err(|err| err.1).unwrap();
}

/// Everything in the folder: a refusal may not even add a file.
fn files(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .map(|path| (path.clone(), std::fs::read(path).unwrap()))
        .collect();
    found.sort();
    found
}

fn refused_and_kept(name: &str, change: impl FnOnce(&mut Value)) {
    refused_and_kept_as(name, OLD_SAVE, |database| saved_with(database, change));
}

fn refused_and_kept_as(name: &str, why: &str, change: impl FnOnce(&str)) {
    let folder = folder(name);
    let database = folder.join("t.sqlite").to_string_lossy().into_owned();
    open(&database, false).unwrap();
    change(&database);
    let before = files(&folder);
    assert_eq!(refuse_old(&shipped(), &database, TABLE).unwrap_err(), why);
    assert_eq!(open(&database, false).unwrap_err(), why);
    assert!(before == files(&folder), "a refusal changed the save");
    // A new game of the same scenario can still be started, beside the old one.
    open(&database, true).unwrap();
    open(&database, false).unwrap();
}

/// R4 and R6. A legacy pin is refused before anything is shown.
#[test]
fn requirement_r6_a_save_pinned_to_python_is_refused_and_left_alone() {
    refused_and_kept("pinned", |campaign| {
        campaign["procedure_state"]["executor"] = json!("python");
    });
}

#[test]
fn a_save_from_before_its_rules_were_pinned_is_refused_and_left_alone() {
    refused_and_kept_as("unpinned", OLD_SAVE, |database| {
        let store = Store::open(&format!("{database}.catalog.sqlite")).unwrap();
        store
            .connection()
            .execute("UPDATE campaigns SET runtime = NULL", [])
            .unwrap();
        store.close().map_err(|err| err.1).unwrap();
    });
}

#[test]
fn a_save_with_a_decision_the_python_table_left_open_is_refused_and_left_alone() {
    refused_and_kept("open", |campaign| {
        campaign["procedure_state"]["pending"] = json!({"kind": "choice", "decision": "d1"});
    });
}

/// The Python table kept more beside a waiting roll than this one does.
fn waiting(resume: Value) -> Value {
    json!({"kind": "waiting_roll", "route": "check", "actor": "pc", "name": "WIS",
        "session": {"pause": {"kind": "waiting_roll", "prompt": "Waiting for the roll",
                              "participant": "pc"}},
        "resume": resume, "decision": "decision_1", "draws": [],
        "spec": {"type": "check", "ability": "WIS", "dc": 9, "actor": "pc"}})
}

#[test]
fn a_roll_that_waited_on_the_python_table_can_still_be_thrown() {
    let folder = folder("waiting");
    let database = folder.join("t.sqlite").to_string_lossy().into_owned();
    saved_with(&database, |campaign| {
        campaign["procedure_state"]["pending"] =
            waiting(json!({"actor": "pc", "ability": "WIS", "request": {}, "faces": []}));
    });
    refuse_old(&shipped(), &database, TABLE).unwrap();
    open(&database, false).unwrap();
}

#[test]
fn a_round_that_waits_in_a_game_with_no_dice_pool_is_let_go() {
    let folder = folder("round");
    let database = folder.join("t.sqlite").to_string_lossy().into_owned();
    saved_with(&database, |campaign| {
        let mut round = waiting(json!({"actor": "pc"}));
        round["spec"] = json!({"type": "roll_round", "actor": "pc"});
        campaign["procedure_state"]["pending"] = round;
    });
    let table = LiveTable::open(&Opening {
        scenario: &shipped(),
        database: &database,
        table: TABLE,
        fresh: false,
        seed: Some("5"),
        ai: None,
    });
    let mut table = table.map_err(String::from).unwrap();
    let check = json!({"type": "check", "ability": "WIS", "dc": 9});
    let asked =
        json!({"method": "POST", "path": "/api/act", "body": check, "gm": true, "seat": ""});
    let Answer::Done(status, answer) = table.request(&asked, &[]).map_err(String::from).unwrap()
    else {
        panic!("a check needs no model");
    };
    assert_eq!(status, 200, "{answer}");
}

#[test]
fn a_roll_half_thrown_on_the_python_table_is_refused_and_left_alone() {
    refused_and_kept("half", |campaign| {
        campaign["procedure_state"]["pending"] = waiting(json!({"actor": "pc", "faces": [4]}));
    });
}

#[test]
fn a_file_older_than_the_pins_is_refused_without_being_brought_up_to_date() {
    let folder = folder("schema");
    let database = folder.join("t.sqlite").to_string_lossy().into_owned();
    saved_with(&database, |_| {});
    let store = Store::open(&format!("{database}.catalog.sqlite")).unwrap();
    store
        .connection()
        .execute_batch("ALTER TABLE campaigns DROP COLUMN runtime")
        .unwrap();
    store.close().map_err(|err| err.1).unwrap();
    let before = files(&folder);
    assert_eq!(open(&database, false).unwrap_err(), OLD_SAVE);
    assert!(before == files(&folder), "a refusal changed the save");
}

/// The names of these folders mean something else in the address SQLite opens a file by.
#[test]
fn a_save_in_a_folder_with_an_odd_name_is_refused_too() {
    for name in ["50% off", "why#not", "caf\u{e9} & co"] {
        refused_and_kept(name, |campaign| {
            campaign["procedure_state"]["executor"] = json!("python");
        });
    }
}

/// A table that stopped at once leaves its last writes in the log beside the save.
#[test]
fn what_is_still_in_the_log_is_read_too() {
    let folder = folder("log");
    let database = folder.join("t.sqlite").to_string_lossy().into_owned();
    open(&database, false).unwrap();
    let catalog = format!("{database}.catalog.sqlite");
    let store = Store::open(&catalog).unwrap();
    let old = "UPDATE campaigns SET runtime = NULL";
    store.connection().execute(old, []).unwrap();
    assert!(std::fs::metadata(format!("{catalog}-wal")).unwrap().len() > 0);
    assert_eq!(
        refuse_old(&shipped(), &database, TABLE).unwrap_err(),
        OLD_SAVE
    );
}

/// 03. The pin stays as it is.
#[test]
fn an_unknown_pin_is_refused() {
    refused_and_kept_as("unknown", UNKNOWN_SAVE, |database| {
        saved_with(database, |campaign| {
            campaign["procedure_state"]["executor"] = json!("future");
        });
    });
}

#[test]
fn a_built_in_game_opens_for_the_first_time_beside_the_place_studio_keeps_for_it() {
    let folder = folder("first");
    let database = folder.join("t.sqlite").to_string_lossy().into_owned();
    let place = campaign_from_scenario(&shipped(), TABLE).unwrap();
    let mut store = Store::open(&database).unwrap();
    store.save_snapshot(&place).unwrap();
    store.close().map_err(|err| err.1).unwrap();
    refuse_old(&shipped(), &database, TABLE).unwrap();
    open(&database, false).unwrap();
    // And it goes on from there.
    open(&database, false).unwrap();
}

#[test]
fn a_written_game_that_the_python_procedures_played_is_refused_and_left_alone() {
    let folder = folder("written");
    let database = folder.join("t.sqlite").to_string_lossy().into_owned();
    let scenario = written(&folder);
    let save = |state: Value| {
        let mut campaign = campaign_from_scenario(&scenario, "table").unwrap();
        campaign["scenario_id"] = campaign["scenario"]["id"].clone();
        campaign["procedure_state"] = state;
        let mut store = Store::open(&database).unwrap();
        store.save_snapshot(&campaign).unwrap();
        store.close().map_err(|err| err.1).unwrap();
    };
    for (state, why) in [
        (json!({"executor": "python"}), OLD_SAVE),
        (json!({"values": {"note": true}}), OLD_SAVE),
        (json!({"pending": {"kind": "choice"}}), OLD_SAVE),
        (json!({"executor": "rust-9"}), UNKNOWN_SAVE),
    ] {
        save(state.clone());
        let before = files(&folder);
        let refused = refuse_old(&scenario, &database, "table").unwrap_err();
        assert_eq!(refused, why, "{state}");
        assert!(before == files(&folder), "a refusal changed the save");
        // Another written game on the same table does not need this save.
        let other = folder.join("pier.yaml");
        let text = std::fs::read_to_string(&scenario).unwrap();
        std::fs::write(&other, text.replacen("id: dock", "id: pier", 1)).unwrap();
        refuse_old(&other, &database, "table").unwrap();
    }
    for state in [
        json!({}),
        json!({"executor": "rust", "values": {"note": true}}),
    ] {
        save(state.clone());
        refuse_old(&scenario, &database, "table").unwrap_or_else(|err| panic!("{state}: {err}"));
    }
}

#[test]
fn an_old_save_is_a_reason_of_its_own() {
    assert_eq!(String::from(Stop::Old), OLD_SAVE);
}
