//! A campaign goes to a file and comes back whole, and nothing else moves.
#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use enedi_core::campaign_backup::{
    back_up, copy_to, has_campaign, keep_before_new, list, read, restore, Reason,
};
use enedi_core::store::Store;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("enedi-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn database(&self) -> String {
        self.0.join("studio.sqlite").to_string_lossy().into_owned()
    }

    fn backups(&self) -> PathBuf {
        self.0.join("backups")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn games(database: &str) -> String {
    format!("{database}.catalog.sqlite")
}

fn campaign(id: &str, scenario: &str, place: &str) -> Value {
    json!({
        "id": id,
        "scenario_id": scenario,
        "ruleset": "harbour",
        "current_location": place,
        "scenario_revision": format!("rev-{scenario}"),
        "entities": {
            "quay": {"id": "quay", "kind": "location", "name": "The Quay", "data": {}},
            "mill": {"id": "mill", "kind": "location", "name": "The Mill", "data": {}},
        },
        "facts": [{"id": "f1", "kind": "clue", "text": "the tide turns", "known_by": ["ada"]}],
        "event_log": [{"id": format!("event-{id}"), "ts": "2026", "type": "move", "payload": {}}],
    })
}

/// A table that its host saved: the state with its settled commands and its seats.
fn save_table(database: &str, id: &str, place: &str) {
    let mut store = Store::open(database).unwrap();
    store
        .upsert_scenario_version(id, &json!({"id": id}), "play", Some(&format!("rev-{id}")))
        .unwrap();
    store.save_snapshot(&campaign(id, id, place)).unwrap();
    let mut live = campaign(id, id, place);
    live["session"] = json!({"command_log": {
        "zz-first": {"seq": 1}, "aa-second": {"seq": 2},
    }});
    let state = json!({
        "campaigns": {id: live},
        "connections": {"secret-connection": id},
        "seats": {"ada": {"connection_id": "secret-connection", "claim_id": "secret-claim"}},
        "tokens": {"host": "secret-host", "guest": "secret-guest"},
        "lobby": ["secret-connection"],
        "roles": {"secret-connection": "player"},
        "connection_tokens": {"secret-connection": "secret-token"},
        "connection_claims": {"secret-connection": "secret-claim"},
        "receipts": {"zz-first": {"code": "OK"}},
        "transcript": [{"text": format!("at {place}")}],
    });
    store.save_session_host(id, &state.to_string()).unwrap();
    store.close().map_err(|err| err.1).unwrap();
}

/// A built-in game, which has a name of its own that the table points to.
fn save_game(database: &str, table: &str, game: &str, place: &str) {
    let mut store = Store::open(&games(database)).unwrap();
    store.save_snapshot(&campaign(game, table, place)).unwrap();
    store
        .save_transcript(game, &format!("[\"{place}\"]"))
        .unwrap();
    store.set_campaign_head(table, table, game).unwrap();
    store.close().map_err(|err| err.1).unwrap();
    write_note(database, game, "gm-desk.json", place);
    write_note(database, game, "seats.json", "secret-claim");
}

fn note(database: &str, game: &str, name: &str) -> PathBuf {
    PathBuf::from(format!("{}.campaigns", games(database)))
        .join(format!("{:x}", Sha256::digest(game.as_bytes())))
        .join(name)
}

fn write_note(database: &str, game: &str, name: &str, text: &str) {
    let path = note(database, game, name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Every row of a save file, as text.
fn rows(path: &str) -> BTreeMap<String, Vec<String>> {
    let store = Store::open(path).unwrap();
    let conn = store.connection();
    let mut names = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
        .unwrap();
    let names: Vec<String> = names
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    names
        .into_iter()
        .map(|table| {
            let mut stmt = conn
                .prepare(&format!("SELECT * FROM \"{table}\" ORDER BY 1, 2"))
                .unwrap();
            let width = stmt.column_count();
            let found = stmt
                .query_map([], |row| {
                    Ok((0..width)
                        .map(|at| format!("{:?}", row.get_ref(at).unwrap()))
                        .collect::<Vec<_>>()
                        .join("|"))
                })
                .unwrap()
                .map(Result::unwrap)
                .collect();
            (table, found)
        })
        .filter(|(_, found): &(String, Vec<String>)| !found.is_empty())
        .collect()
}

fn everything(database: &str) -> [BTreeMap<String, Vec<String>>; 2] {
    [rows(database), rows(&games(database))]
}

fn state(database: &str, id: &str) -> Value {
    let store = Store::open(database).unwrap();
    let text = store.load_session_host(id).unwrap().unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn a_backup_brings_the_campaign_back_and_keeps_the_one_it_replaces() {
    let folder = Folder::new("backup-round");
    let db = folder.database();
    save_table(&db, "dock", "quay");
    save_table(&db, "moor", "quay");
    let saved = back_up(
        &db,
        "dock",
        "The Dock: a tale",
        Reason::Asked,
        &folder.backups(),
    )
    .unwrap();
    assert_eq!(saved.place, "The Quay");
    assert_eq!(read(&saved.file).unwrap(), saved);
    let name = saved.file.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("The Dock a tale 20"), "{name}");
    assert!(name.ends_with(".enedi-backup"), "{name}");

    save_table(&db, "dock", "mill");
    let moor = state(&db, "moor");
    let done = restore(&db, "dock", &saved.file, &folder.backups()).unwrap();
    let back = state(&db, "dock");
    assert_eq!(back["campaigns"]["dock"]["current_location"], "quay");
    assert_eq!(back["transcript"][0]["text"], "at quay");
    assert_eq!(back["receipts"]["zz-first"]["code"], "OK");
    let log = back["campaigns"]["dock"]["session"]["command_log"].as_object();
    let log: Vec<&String> = log.unwrap().keys().collect();
    assert_eq!(log, ["zz-first", "aa-second"], "commands keep their order");
    let snapshot = Store::open(&db).unwrap().load_snapshot("dock").unwrap();
    assert_eq!(snapshot["current_location"], "quay");
    assert_eq!(state(&db, "moor"), moor, "another campaign stays as it was");

    // The campaign that was replaced can come back the same way.
    let replaced = done.replaced.unwrap();
    assert_eq!(replaced.reason, Reason::Replaced);
    assert_eq!(replaced.place, "The Mill");
    let listed = list(&folder.backups(), "dock");
    assert_eq!(listed.len(), 2);
    assert!(list(&folder.backups(), "moor").is_empty());
    restore(&db, "dock", &replaced.file, &folder.backups()).unwrap();
    let back = state(&db, "dock");
    assert_eq!(back["campaigns"]["dock"]["current_location"], "mill");
}

#[test]
fn a_built_in_game_comes_back_with_its_notes_and_its_other_games_stay() {
    let folder = Folder::new("backup-game");
    let db = folder.database();
    save_table(&db, "dock", "quay");
    save_game(&db, "dock", "dock-1", "quay");
    let saved = back_up(&db, "dock", "Dock", Reason::Asked, &folder.backups()).unwrap();
    assert_eq!(saved.place, "The Quay");

    // The same game went on.
    save_game(&db, "dock", "dock-1", "mill");
    write_note(&db, "dock-1", "session-log.md", "later");
    restore(&db, "dock", &saved.file, &folder.backups()).unwrap();
    let store = Store::open(&games(&db)).unwrap();
    let game = store.load_snapshot("dock-1").unwrap();
    assert_eq!(game["current_location"], "quay");
    assert_eq!(
        store.read_transcript("dock-1").unwrap().unwrap(),
        "[\"quay\"]"
    );
    drop(store);
    let text = |name: &str| std::fs::read_to_string(note(&db, "dock-1", name)).ok();
    assert_eq!(text("gm-desk.json").as_deref(), Some("quay"));
    assert_eq!(text("session-log.md"), None);

    // A new game is on the table. It stays saved, and the table goes back.
    save_game(&db, "dock", "dock-2", "mill");
    restore(&db, "dock", &saved.file, &folder.backups()).unwrap();
    let store = Store::open(&games(&db)).unwrap();
    let head = store.campaign_head("dock", "dock").unwrap();
    assert_eq!(head.as_deref(), Some("dock-1"));
    let other = store.load_snapshot("dock-2").unwrap();
    assert_eq!(other["current_location"], "mill");
}

#[test]
fn a_backup_restores_where_nothing_was_saved() {
    let here = Folder::new("backup-here");
    let there = Folder::new("backup-there");
    save_table(&here.database(), "dock", "quay");
    save_game(&here.database(), "dock", "dock-1", "mill");
    let saved = back_up(
        &here.database(),
        "dock",
        "Dock",
        Reason::Asked,
        &here.backups(),
    )
    .unwrap();
    let copy = copy_to(&saved.file, &there.0).unwrap();
    let again = copy_to(&saved.file, &there.0).unwrap();
    assert_ne!(copy, again, "a copy never takes another file's place");

    let db = there.database();
    assert!(!has_campaign(&db, "dock"));
    let done = restore(&db, "dock", &copy, &there.backups()).unwrap();
    assert!(done.replaced.is_none());
    assert!(!there.backups().exists());
    assert!(has_campaign(&db, "dock"));
    let theirs = rows(&games(&db));
    let ours = rows(&games(&here.database()));
    assert!(theirs == ours && !ours["entities"].is_empty());
}

#[test]
fn restoring_the_first_built_in_game_still_copies_the_older_tables() {
    let here = Folder::new("backup-adopt-here");
    let there = Folder::new("backup-adopt-there");
    save_table(&here.database(), "dock", "quay");
    save_game(&here.database(), "dock", "dock-1", "mill");
    let saved = back_up(
        &here.database(),
        "dock",
        "Dock",
        Reason::Asked,
        &here.backups(),
    )
    .unwrap();
    // Before built-in games had a file of their own, they were saved in the main one.
    save_table(&there.database(), "moor", "quay");
    restore(&there.database(), "dock", &saved.file, &there.backups()).unwrap();
    let store = Store::open(&games(&there.database())).unwrap();
    assert!(store.load_snapshot("moor").is_ok());
    assert!(store.load_snapshot("dock-1").is_ok());
}

#[test]
fn a_backup_lets_nobody_in() {
    let folder = Folder::new("backup-secrets");
    let db = folder.database();
    save_table(&db, "dock", "quay");
    save_table(&db, "moor", "mill");
    save_game(&db, "dock", "dock-1", "quay");
    let saved = back_up(&db, "dock", "Dock", Reason::Asked, &folder.backups()).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&saved.file).unwrap()).unwrap();
    for at in 0..zip.len() {
        let mut entry = zip.by_index(at).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("secret-"), "{}", entry.name().unwrap());
        assert!(!text.contains("moor"), "{}", entry.name().unwrap());
    }
    let done = restore(&db, "dock", &saved.file, &folder.backups()).unwrap();
    assert!(done.replaced.is_some());
    let back = state(&db, "dock");
    assert!(
        back["tokens"].is_null() && back["seats"].is_null(),
        "{back}"
    );
}

/// Write `file` again with one entry changed.
fn altered(file: &Path, to: &Path, name: &str, change: impl Fn(Vec<u8>) -> Vec<u8>) {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
    for at in 0..zip.len() {
        let mut entry = zip.by_index(at).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        let options = zip::write::SimpleFileOptions::default();
        out.start_file(entry.name().unwrap().into_owned(), options)
            .unwrap();
        if entry.name().unwrap() == name {
            bytes = change(bytes);
        }
        out.write_all(&bytes).unwrap();
    }
    out.finish().unwrap();
}

/// Run SQL on the save file inside a backup.
fn rewritten(file: &Path, to: &Path, part: &str, sql: &str) {
    altered(file, to, part, |bytes| {
        let path = to.with_extension("sqlite");
        std::fs::write(&path, bytes).unwrap();
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(sql).unwrap();
        drop(conn);
        std::fs::read(&path).unwrap()
    });
}

#[test]
fn a_file_that_cannot_be_restored_changes_nothing() {
    let folder = Folder::new("backup-refused");
    let db = folder.database();
    save_table(&db, "dock", "quay");
    save_game(&db, "dock", "dock-1", "quay");
    save_table(&db, "moor", "quay");
    save_game(&db, "moor", "moor-1", "quay");
    let good = back_up(&db, "dock", "Dock", Reason::Asked, &folder.0.join("good")).unwrap();
    save_table(&db, "dock", "mill");
    save_game(&db, "dock", "dock-1", "mill");
    let before = everything(&db);
    let bad = folder.0.join("bad.enedi-backup");
    let refused = |why: &str| {
        let err = restore(&db, "dock", &bad, &folder.backups()).unwrap_err();
        assert!(err.contains(why), "{err}");
        assert!(everything(&db) == before, "{why}");
        let desk = std::fs::read_to_string(note(&db, "dock-1", "gm-desk.json")).unwrap();
        assert_eq!(desk, "mill");
    };

    std::fs::write(&bad, "not a zip").unwrap();
    refused("not an Enedi backup");
    let whole = std::fs::read(&good.file).unwrap();
    std::fs::write(&bad, &whole[..whole.len() / 2]).unwrap();
    refused("not an Enedi backup");
    altered(&good.file, &bad, "backup.json", |_| b"{}".to_vec());
    refused("not an Enedi backup");
    altered(&good.file, &bad, "backup.json", |bytes| {
        let text = String::from_utf8(bytes).unwrap();
        text.replace("\"version\":1", "\"version\":2").into_bytes()
    });
    refused("newer Enedi");
    altered(&good.file, &bad, "saves.sqlite", |mut bytes| {
        for byte in &mut bytes[4096..12288] {
            *byte = 0x5a;
        }
        bytes
    });
    refused("damaged");
    rewritten(&good.file, &bad, "saves.sqlite", "PRAGMA user_version = 99");
    refused("newer Enedi");
    rewritten(
        &good.file,
        &bad,
        "saves.sqlite",
        "CREATE TRIGGER odd AFTER INSERT ON facts BEGIN DELETE FROM campaigns; END",
    );
    refused("damaged");
    let empty = "PRAGMA foreign_keys=OFF; DELETE FROM campaign_heads; DELETE FROM campaigns";
    rewritten(&good.file, &bad, "saves.sqlite", empty);
    let part = folder.0.join("part.enedi-backup");
    std::fs::rename(&bad, &part).unwrap();
    rewritten(&part, &bad, "games.sqlite", empty);
    refused("damaged");
    assert!(!folder.backups().exists(), "a bad file makes no backup");

    // A table this version does not have would lose its rows without a word.
    rewritten(
        &good.file,
        &bad,
        "saves.sqlite",
        "CREATE TABLE later (campaign_id TEXT); INSERT INTO later VALUES ('dock')",
    );
    refused("newer Enedi");
    // It names the game that another table plays.
    rewritten(
        &good.file,
        &bad,
        "games.sqlite",
        "PRAGMA foreign_keys=OFF;
         UPDATE campaigns SET id='moor-1'; UPDATE campaign_heads SET campaign_id='moor-1'",
    );
    refused("another table");

    let err = restore(&db, "moor", &good.file, &folder.backups()).unwrap_err();
    assert!(err.contains("another game, Dock"), "{err}");
    let err = back_up(&db, "fen", "Fen", Reason::Asked, &folder.backups()).unwrap_err();
    assert!(err.contains("no saved campaign"), "{err}");

    // The copy of the campaign on the table comes first, or nothing happens.
    let blocked = folder.0.join("blocked");
    std::fs::write(&blocked, "a file").unwrap();
    let err = restore(&db, "dock", &good.file, &blocked).unwrap_err();
    assert!(err.starts_with("Nothing was restored"), "{err}");
    assert!(everything(&db) == before);
}

#[test]
fn a_new_campaign_keeps_the_old_one_or_does_not_start() {
    let folder = Folder::new("before-new");
    let db = folder.database();
    let keep = |to: &Path| keep_before_new(&db, "dock", "Dock", to);
    assert!(keep(&folder.backups()).unwrap().is_none());
    save_table(&db, "moor", "mill");
    assert!(keep(&folder.backups()).unwrap().is_none());
    assert!(!folder.backups().exists());

    save_table(&db, "dock", "quay");
    let kept = keep(&folder.backups()).unwrap().unwrap();
    assert_eq!(kept.reason, Reason::NewCampaign);
    assert_eq!(list(&folder.backups(), "dock"), [kept]);

    let blocked = folder.0.join("blocked");
    std::fs::write(&blocked, "a file").unwrap();
    let err = keep(&blocked).unwrap_err();
    assert!(err.contains("could not be backed up"), "{err}");
    // A save that cannot be read is not an empty one.
    std::fs::write(
        &db,
        "not a save file, but as long as the start of one ".repeat(20),
    )
    .unwrap();
    let err = keep(&folder.backups()).unwrap_err();
    assert!(err.contains("could not be backed up"), "{err}");
}

/// Every table is copied by its campaign, shared, or left out on purpose.
#[test]
fn no_table_is_forgotten() {
    let store = Store::open(":memory:").unwrap();
    let mut stmt = store
        .connection()
        .prepare(
            "SELECT m.name FROM sqlite_master m WHERE m.type='table'
             AND NOT EXISTS (SELECT 1 FROM pragma_table_info(m.name) WHERE name='campaign_id')
             ORDER BY m.name",
        )
        .unwrap();
    let names: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    // The outbox holds deliveries still to make from this computer.
    assert_eq!(
        names,
        [
            "campaigns",
            "procedure_outbox",
            "procedure_plans",
            "scenario_versions"
        ]
    );
}
