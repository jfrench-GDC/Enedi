//! Back up one saved campaign to a file, and bring it back.
//!
//! A backup is a zip: `backup.json` says what it is, one SQLite file holds the
//! campaign's rows from each of the two save files, and the GM's notes are beside
//! them. Seats, invites and connections stay out, so a backup lets nobody in.
//!
//! Restoring first backs up the campaign it takes the place of. A file that cannot
//! be restored leaves everything as it was.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use rusqlite::{params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::game_files::{adopt_saved_tables, catalog_database};
use crate::host_store::{ensure_past_commands, probe_sqlite_file};
use crate::native_host::is_saved;
use crate::store::{iso_utc, Store};

/// What a backup's file name ends with.
pub const EXTENSION: &str = "enedi-backup";

const FORMAT: &str = "enedi-campaign-backup";
const VERSION: u32 = 1;
const MANIFEST: &str = "backup.json";
/// The table's own save file, and the one built-in games are played in.
const PARTS: [&str; 2] = ["saves.sqlite", "games.sqlite"];
/// What the GM's desk keeps beside a save file. Seat claims are there too, and stay out.
const NOTES: [&str; 2] = ["gm-desk.json", "session-log.md"];
/// Who is at the table, and what lets them in.
const PRESENCE: [&str; 7] = [
    "connections",
    "seats",
    "tokens",
    "lobby",
    "roles",
    "connection_tokens",
    "connection_claims",
];
const LARGEST: u64 = 2 << 30;
const DAMAGED: &str = "This backup is damaged, so it can't be restored.";
const NOT_ONE: &str = "This file is not an Enedi backup.";
const NEWER: &str = "This backup was made by a newer Enedi. Update Enedi to restore it.";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// The person asked for it.
    Asked,
    /// It was the campaign on the table when another backup was restored.
    Replaced,
    /// It was the campaign on the table when a new one was started.
    NewCampaign,
}

/// What a backup says about itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Backup {
    format: String,
    version: u32,
    /// The table it belongs to, which Studio names after the scenario.
    pub campaign: String,
    pub title: String,
    pub made_at: String,
    pub reason: Reason,
    /// Where the party was.
    #[serde(default)]
    pub place: String,
    #[serde(skip)]
    pub file: PathBuf,
}

#[derive(Debug)]
pub struct Restored {
    pub backup: Backup,
    /// The campaign that was on the table before.
    pub replaced: Option<Backup>,
}

/// A folder that is gone when the work is done.
struct Work(PathBuf);

impl Work {
    fn new() -> Result<Self, String> {
        let name = crate::native_desk::fresh_id("enedi-backup");
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).map_err(disk)?;
        Ok(Self(folder))
    }

    fn part(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn disk(err: std::io::Error) -> String {
    err.to_string()
}

fn sql(err: rusqlite::Error) -> String {
    err.to_string()
}

/// Whether there is a saved campaign to back up.
pub fn has_campaign(database: &str, campaign: &str) -> bool {
    is_saved(database, campaign) || is_saved(&catalog_database(database), campaign)
}

/// Write the saved campaign to a new file in `folder`. The table may be running.
pub fn back_up(
    database: &str,
    campaign: &str,
    title: &str,
    reason: Reason,
    folder: &Path,
) -> Result<Backup, String> {
    if !has_campaign(database, campaign) {
        return Err("There is no saved campaign to back up yet.".into());
    }
    let work = Work::new()?;
    let mut parts = Vec::new();
    let mut notes = Vec::new();
    let mut place = String::new();
    for (name, live) in PARTS.iter().zip(save_files(database)) {
        if !Path::new(&live).is_file() {
            continue;
        }
        let part = work.part(name);
        let games = take_out(&live, &part, campaign)?;
        if let Some(found) = place_in(&part, campaign, &games)? {
            place = found;
        }
        for game in &games {
            for note in NOTES {
                if let Ok(bytes) = fs::read(notes_folder(&live, game).join(note)) {
                    notes.push((note_name(name, game, note), bytes));
                }
            }
        }
        parts.push((*name, part));
    }
    let mut backup = Backup {
        format: FORMAT.into(),
        version: VERSION,
        campaign: campaign.into(),
        title: title.into(),
        made_at: iso_utc(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        ),
        reason,
        place,
        file: PathBuf::new(),
    };
    fs::create_dir_all(folder).map_err(disk)?;
    let packed = work.0.join("packed");
    pack(&packed, &backup, &parts, &notes)?;
    backup.file = put_beside(&packed, folder, &backup)?;
    Ok(backup)
}

/// Backups are kept beside the save file.
pub fn folder_beside(database: &str) -> PathBuf {
    Path::new(database).with_file_name("backups")
}

/// Back up the campaign that a new one takes the place of, if there is one. A save
/// that cannot be read is an error here, since the new campaign would write over it.
pub fn keep_before_new(
    database: &str,
    campaign: &str,
    title: &str,
    folder: &Path,
) -> Result<Option<Backup>, String> {
    let kept = (|| {
        for live in save_files(database) {
            if has_rows(&live, campaign)? {
                return back_up(database, campaign, title, Reason::NewCampaign, folder).map(Some);
            }
        }
        Ok(None)
    })();
    kept.map_err(|err| {
        format!("The campaign you have now could not be backed up, so it was left as it is. {err}")
    })
}

/// Take a campaign out of a save, so that another may start under its name. Whoever
/// asks has backed it up.
pub fn make_room(database: &str, campaign: &str) -> Result<(), String> {
    let mut store = Store::open(database)?;
    let tx = store.connection_mut().transaction().map_err(sql)?;
    tx.pragma_update(None, "defer_foreign_keys", "ON")
        .map_err(sql)?;
    let games = games_of(&tx, "main", campaign)?;
    clear(&tx, "main", campaign, &games)?;
    tx.commit().map_err(sql)
}

fn has_rows(file: &str, campaign: &str) -> Result<bool, String> {
    if !Path::new(file).exists() {
        return Ok(false);
    }
    let live = rusqlite::Connection::open(file).map_err(sql)?;
    live.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(sql)?;
    for (table, column) in [
        ("campaigns", "id"),
        ("session_host", "campaign_id"),
        ("campaign_heads", "slot"),
    ] {
        let found = live
            .prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1")
            .and_then(|mut stmt| stmt.exists([table]))
            .map_err(sql)?
            && live
                .prepare(&format!("SELECT 1 FROM {table} WHERE {column}=?1"))
                .and_then(|mut stmt| stmt.exists([campaign]))
                .map_err(sql)?;
        if found {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What a file says it is a backup of.
pub fn read(file: &Path) -> Result<Backup, String> {
    let opened = File::open(file).map_err(|err| format!("The backup could not be read: {err}"))?;
    let mut zip = zip::ZipArchive::new(opened).map_err(|_| NOT_ONE.to_string())?;
    let mut text = String::new();
    zip.by_name(MANIFEST)
        .map_err(|_| NOT_ONE.to_string())?
        .take(1 << 20)
        .read_to_string(&mut text)
        .map_err(|_| DAMAGED.to_string())?;
    let said: Value = serde_json::from_str(&text).map_err(|_| DAMAGED.to_string())?;
    if said["format"] != FORMAT {
        return Err(NOT_ONE.into());
    }
    if said["version"].as_u64() > Some(u64::from(VERSION)) {
        return Err(NEWER.into());
    }
    let mut backup: Backup = serde_json::from_value(said).map_err(|_| DAMAGED.to_string())?;
    backup.file = file.to_path_buf();
    Ok(backup)
}

/// The backups of one campaign in `folder`, newest first.
pub fn list(folder: &Path, campaign: &str) -> Vec<Backup> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<Backup> = files
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|end| end == EXTENSION))
        .filter_map(|path| read(&path).ok())
        .filter(|backup| backup.campaign == campaign)
        .collect();
    // Two of the same second differ by a number at the end of the later one's name.
    let order = |backup: &Backup| {
        let name = backup.file.clone();
        (backup.made_at.clone(), name.as_os_str().len(), name)
    };
    found.sort_by_key(|backup| std::cmp::Reverse(order(backup)));
    found
}

/// Copy a backup somewhere else, under a name nothing there has.
pub fn copy_to(file: &Path, folder: &Path) -> Result<PathBuf, String> {
    let backup = read(file)?;
    fs::create_dir_all(folder).map_err(disk)?;
    put_beside(file, folder, &backup)
}

/// Put the campaign in `file` on the table. The one that is there now is backed up
/// to `kept` first. The table must not be running.
pub fn restore(
    database: &str,
    campaign: &str,
    file: &Path,
    kept: &Path,
) -> Result<Restored, String> {
    let backup = read(file)?;
    if backup.campaign != campaign {
        return Err(format!(
            "This is a backup of another game, {}.",
            backup.title
        ));
    }
    let work = Work::new()?;
    let notes = unpack(file, &work)?;
    let mut taken = Vec::new();
    for part in PARTS {
        let path = work.part(part);
        taken.push(if Path::new(&path).is_file() {
            let games = check(&path, campaign)?;
            Some((path, games))
        } else {
            None
        });
    }
    if !taken
        .iter()
        .flatten()
        .any(|(path, games)| holds_a_game(path, games).unwrap_or(false))
    {
        return Err(DAMAGED.into());
    }

    let replaced = has_campaign(database, campaign)
        .then(|| back_up(database, campaign, &backup.title, Reason::Replaced, kept))
        .transpose()
        .map_err(|err| {
            format!("Nothing was restored, because the campaign you have now could not be backed up first. {err}")
        })?;

    let files = save_files(database);
    if let Some(folder) = Path::new(database).parent() {
        fs::create_dir_all(folder).map_err(disk)?;
    }
    // The first game in a new file would hide the older tables still to be copied there.
    adopt_saved_tables(database, &files[1])?;
    let mut live = Store::open(database)?;
    ensure_past_commands(live.connection())?;
    let games = Path::new(&files[1]).is_file() || taken[1].is_some();
    if games {
        let store = Store::open(&files[1])?;
        ensure_past_commands(store.connection())?;
        store.close().map_err(|err| err.1)?;
        attach(live.connection(), &files[1], "live1")?;
    }
    for (n, part) in taken.iter().enumerate() {
        if let Some((path, _)) = part {
            attach(live.connection(), path, &format!("taken{n}"))?;
        }
    }

    let mut moves = Vec::new();
    let tx = live
        .connection_mut()
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(sql)?;
    tx.pragma_update(None, "defer_foreign_keys", "ON")
        .map_err(sql)?;
    for (n, part) in taken.iter().enumerate() {
        let to = if n == 0 { "main" } else { "live1" };
        if n == 1 && !games {
            continue;
        }
        let mut ids = own_names(campaign);
        for game in part.iter().flat_map(|(_, games)| games) {
            if !ids.contains(game) {
                refuse_another_table(&tx, to, game, campaign)?;
                ids.push(game.clone());
            }
        }
        clear(&tx, to, campaign, &ids)?;
        if part.is_none() {
            continue;
        }
        copy_rows(&tx, &format!("taken{n}"), to, campaign, &ids)?;
        for game in &ids {
            for note in NOTES {
                let place = notes_folder(&files[n], game).join(note);
                let name = note_name(PARTS[n], game, note);
                let held = notes.iter().find(|(held, _)| *held == name);
                moves.push((place, held.map(|(_, bytes)| bytes)));
            }
        }
    }
    // The notes wait beside the old ones until the rows are in.
    for (place, bytes) in &moves {
        if let (Some(bytes), Some(folder)) = (bytes, place.parent()) {
            fs::create_dir_all(folder)
                .and_then(|()| fs::write(draft(place), bytes))
                .map_err(disk)?;
        }
    }
    tx.commit().map_err(sql)?;
    for (place, bytes) in &moves {
        let done = match bytes {
            Some(_) => fs::rename(draft(place), place),
            None if place.exists() => fs::remove_file(place),
            None => Ok(()),
        };
        done.map_err(|err| format!("The campaign is restored, but not the GM's notes: {err}"))?;
    }
    Ok(Restored { backup, replaced })
}

fn draft(place: &Path) -> PathBuf {
    place.with_extension("restoring")
}

fn save_files(database: &str) -> [String; 2] {
    [database.to_string(), catalog_database(database)]
}

fn notes_folder(live: &str, game: &str) -> PathBuf {
    PathBuf::from(format!("{live}.campaigns")).join(scope(game))
}

fn scope(game: &str) -> String {
    format!("{:x}", Sha256::digest(game.as_bytes()))
}

fn note_name(part: &str, game: &str, note: &str) -> String {
    format!("{part}.notes/{}/{note}", scope(game))
}

/// The table's campaign, and that campaign set aside while a host page plays
/// another scenario at the same table.
fn own_names(campaign: &str) -> Vec<String> {
    vec![campaign.to_string(), format!("{campaign}--{campaign}")]
}

/// Every name the campaign has rows under. A built-in game has a name of its own,
/// and the table points to it.
fn games_of(conn: &Connection, schema: &str, campaign: &str) -> Result<Vec<String>, String> {
    let mut names = own_names(campaign);
    let head: Option<String> = conn
        .query_row(
            &format!(
                "SELECT campaign_id FROM {schema}.campaign_heads WHERE slot=?1 AND scenario_id=?1"
            ),
            [campaign],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql)?;
    names.extend(head.filter(|id| !names.contains(id)));
    Ok(names)
}

fn attach(conn: &Connection, file: &str, name: &str) -> Result<(), String> {
    conn.execute(&format!("ATTACH DATABASE ?1 AS {name}"), [file])
        .map(|_| ())
        .map_err(sql)
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn holes(count: usize) -> String {
    vec!["?"; count].join(",")
}

fn columns(conn: &Connection, schema: &str, table: &str) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info(?1, ?2)")
        .map_err(sql)?;
    let rows = stmt
        .query_map([table, schema], |row| row.get(0))
        .map_err(sql)?;
    rows.collect::<Result<_, _>>().map_err(sql)
}

fn tables(conn: &Connection, schema: &str) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT name FROM {schema}.sqlite_master
             WHERE type='table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY name"
        ))
        .map_err(sql)?;
    let rows = stmt.query_map([], |row| row.get(0)).map_err(sql)?;
    rows.collect::<Result<_, _>>().map_err(sql)
}

/// The tables with rows of one campaign, and the column that names it.
fn campaign_tables(conn: &Connection, schema: &str) -> Result<Vec<(String, &'static str)>, String> {
    let mut found = vec![("campaigns".to_string(), "id")];
    for table in tables(conn, schema)? {
        // A pointer belongs to the table, not to the game it points to.
        if table != "campaign_heads"
            && columns(conn, schema, &table)?
                .iter()
                .any(|name| name == "campaign_id")
        {
            found.push((table, "campaign_id"));
        }
    }
    Ok(found)
}

/// Copy the campaign's rows from one attached file to another.
fn copy_rows(
    conn: &Connection,
    from: &str,
    to: &str,
    campaign: &str,
    ids: &[String],
) -> Result<(), String> {
    let marks = holes(ids.len());
    for (table, key) in campaign_tables(conn, from)? {
        let names = columns(conn, from, &table)?;
        let known = columns(conn, to, &table)?;
        // What this version has no place for would be lost without a word.
        if names.iter().any(|name| !known.contains(name)) {
            return Err(NEWER.into());
        }
        let names: Vec<String> = names.iter().map(|name| quoted(name)).collect();
        let (names, table) = (names.join(","), quoted(&table));
        // Settled commands are read back in the order they were written.
        conn.execute(
            &format!(
                "INSERT INTO {to}.{table} ({names})
                 SELECT {names} FROM {from}.{table} WHERE {key} IN ({marks}) ORDER BY rowid"
            ),
            params_from_iter(ids),
        )
        .map_err(sql)?;
    }
    conn.execute(
        &format!(
            "INSERT INTO {to}.campaign_heads (slot, scenario_id, campaign_id)
             SELECT slot, scenario_id, campaign_id FROM {from}.campaign_heads
             WHERE slot=?1 AND scenario_id=?1"
        ),
        [campaign],
    )
    .map_err(sql)?;
    // Campaigns share these, and a copy that is already there is the same one.
    for (table, key, named_by) in [
        (
            "scenario_versions",
            "revision",
            "scenario_revision FROM campaigns WHERE id",
        ),
        (
            "procedure_plans",
            "digest",
            "digest FROM procedure_sessions WHERE campaign_id",
        ),
    ] {
        let names = columns(conn, from, table)?;
        let names: Vec<String> = names.iter().map(|name| quoted(name)).collect();
        let names = names.join(",");
        let named_by = named_by.replace("FROM ", &format!("FROM {from}."));
        conn.execute(
            &format!(
                "INSERT OR IGNORE INTO {to}.{table} ({names})
                 SELECT {names} FROM {from}.{table}
                 WHERE {key} IN (SELECT {named_by} IN ({marks}))"
            ),
            params_from_iter(ids),
        )
        .map_err(sql)?;
    }
    Ok(())
}

fn clear(conn: &Connection, schema: &str, campaign: &str, ids: &[String]) -> Result<(), String> {
    conn.execute(
        &format!("DELETE FROM {schema}.campaign_heads WHERE slot=?1 AND scenario_id=?1"),
        [campaign],
    )
    .map_err(sql)?;
    for (table, key) in campaign_tables(conn, schema)? {
        conn.execute(
            &format!(
                "DELETE FROM {schema}.{} WHERE {key} IN ({})",
                quoted(&table),
                holes(ids.len())
            ),
            params_from_iter(ids),
        )
        .map_err(sql)?;
    }
    Ok(())
}

/// Write the campaign's rows to a new file, without who was at the table.
fn take_out(live: &str, part: &str, campaign: &str) -> Result<Vec<String>, String> {
    // Opening the save brings an older one up to this version's tables.
    Store::open(live)?.close().map_err(|err| err.1)?;
    let mut store = Store::open(part)?;
    attach(store.connection(), live, "live")?;
    let tx = store.connection_mut().transaction().map_err(sql)?;
    tx.pragma_update(None, "defer_foreign_keys", "ON")
        .map_err(sql)?;
    let held = tables(&tx, "main")?;
    for table in tables(&tx, "live")? {
        if !held.contains(&table) {
            let made: String = tx
                .query_row(
                    "SELECT sql FROM live.sqlite_master WHERE type='table' AND name=?1",
                    [&table],
                    |row| row.get(0),
                )
                .map_err(sql)?;
            tx.execute_batch(&made).map_err(sql)?;
        }
    }
    let games = games_of(&tx, "live", campaign)?;
    copy_rows(&tx, "live", "main", campaign, &games)?;
    leave_presence_out(&tx)?;
    tx.commit().map_err(sql)?;
    let conn = store.connection();
    conn.execute("DETACH DATABASE live", []).map_err(sql)?;
    // One file, with nothing left in a journal beside it, and no trace of what was cut.
    conn.query_row("PRAGMA journal_mode=DELETE", [], |_| Ok(()))
        .map_err(sql)?;
    conn.execute("VACUUM", []).map_err(sql)?;
    store.close().map_err(|err| err.1)?;
    probe_sqlite_file(part)?;
    Ok(games)
}

fn leave_presence_out(conn: &Connection) -> Result<(), String> {
    let mut stmt = conn
        .prepare("SELECT campaign_id, state FROM main.session_host")
        .map_err(sql)?;
    let rows: Vec<(String, String)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(sql)?
        .collect::<Result<_, _>>()
        .map_err(sql)?;
    for (id, state) in rows {
        let mut state: Value =
            serde_json::from_str(&state).map_err(|_| "The saved table is unreadable.")?;
        if let Some(state) = state.as_object_mut() {
            for key in PRESENCE {
                state.shift_remove(key);
            }
        }
        conn.execute(
            "UPDATE main.session_host SET state=?1 WHERE campaign_id=?2",
            [state.to_string(), id],
        )
        .map_err(sql)?;
    }
    Ok(())
}

/// The name of the place the party is in.
fn place_in(part: &str, campaign: &str, games: &[String]) -> Result<Option<String>, String> {
    let store = Store::open(part)?;
    let held = store.load_session_host(campaign)?;
    let state: Value = held
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let live = &state["campaigns"][campaign];
    if let Some(here) = live["current_location"].as_str() {
        let places = live["locations"].as_array().into_iter().flatten();
        let named = places
            .filter(|place| place["id"] == here)
            .find_map(|place| place["name"].as_str());
        if let Some(name) = named {
            return Ok(Some(name.to_string()));
        }
    }
    // The table's pointer comes last, and leads to the game that is being played.
    for game in games.iter().rev() {
        let name: Option<String> = store
            .connection()
            .query_row(
                "SELECT e.name FROM campaigns c JOIN entities e
                 ON e.campaign_id = c.id AND e.id = c.current_location WHERE c.id = ?1",
                [game],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql)?;
        if name.is_some() {
            return Ok(name);
        }
    }
    Ok(None)
}

fn pack(
    packed: &Path,
    backup: &Backup,
    parts: &[(&str, String)],
    notes: &[(String, Vec<u8>)],
) -> Result<(), String> {
    let failed = |err: zip::result::ZipError| err.to_string();
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    let mut zip = zip::ZipWriter::new(File::create(packed).map_err(disk)?);
    zip.start_file(MANIFEST, options).map_err(failed)?;
    zip.write_all(json!(backup).to_string().as_bytes())
        .map_err(disk)?;
    for (name, path) in parts {
        zip.start_file(*name, options).map_err(failed)?;
        let mut part = File::open(path).map_err(disk)?;
        std::io::copy(&mut part, &mut zip).map_err(disk)?;
    }
    for (name, bytes) in notes {
        zip.start_file(name.as_str(), options).map_err(failed)?;
        zip.write_all(bytes).map_err(disk)?;
    }
    zip.finish().map_err(failed)?.sync_all().map_err(disk)
}

/// Copy a finished backup into `folder`, whole, under a name nothing there has.
fn put_beside(packed: &Path, folder: &Path, backup: &Backup) -> Result<PathBuf, String> {
    let title: String = backup
        .title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -'".contains(c) {
                c
            } else {
                ' '
            }
        })
        .take(80)
        .collect();
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = if title.is_empty() { "Campaign" } else { &title };
    let made = backup.made_at.replace('T', " ").replace([':', 'Z'], "");
    for n in 1..1000 {
        let again = if n == 1 {
            String::new()
        } else {
            format!(" ({n})")
        };
        let file = folder.join(format!("{title} {made}{again}.{EXTENSION}"));
        match OpenOptions::new().write(true).create_new(true).open(&file) {
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(disk(err)),
        }
        // The empty file holds the name until the whole one takes its place.
        let part = file.with_extension("part");
        let done = fs::copy(packed, &part).and_then(|_| fs::rename(&part, &file));
        return match done {
            Ok(()) => Ok(file),
            Err(err) => {
                let _ = fs::remove_file(&part);
                let _ = fs::remove_file(&file);
                Err(disk(err))
            }
        };
    }
    Err("There are too many backups with that name.".into())
}

/// Lay out the save files in a backup, and return its notes. Only names that this
/// module writes are read, so a file cannot reach outside the folder.
fn unpack(file: &Path, work: &Work) -> Result<Vec<(String, Vec<u8>)>, String> {
    let damaged = |_| DAMAGED.to_string();
    let mut zip =
        zip::ZipArchive::new(File::open(file).map_err(disk)?).map_err(|_| NOT_ONE.to_string())?;
    let mut notes = Vec::new();
    for at in 0..zip.len() {
        let mut entry = zip.by_index(at).map_err(|_| DAMAGED.to_string())?;
        let name = entry.name().map_err(|_| DAMAGED.to_string())?.into_owned();
        if entry.size() > LARGEST {
            return Err("This backup is too large to restore.".into());
        }
        if PARTS.contains(&name.as_str()) {
            let mut out = File::create(work.part(&name)).map_err(disk)?;
            std::io::copy(&mut (&mut entry).take(LARGEST), &mut out).map_err(damaged)?;
        } else if name.contains(".notes/") {
            let mut bytes = Vec::new();
            (&mut entry)
                .take(64 << 20)
                .read_to_end(&mut bytes)
                .map_err(damaged)?;
            notes.push((name, bytes));
        }
    }
    Ok(notes)
}

/// Refuse a save file that is damaged, newer or not one of ours, and name its games.
fn check(part: &str, campaign: &str) -> Result<Vec<String>, String> {
    let (_, version) = probe_sqlite_file(part).map_err(|_| DAMAGED.to_string())?;
    if version > crate::store::SCHEMA_VERSION {
        return Err(NEWER.into());
    }
    let conn = Connection::open(part).map_err(|_| DAMAGED.to_string())?;
    let odd: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type IN ('trigger', 'view')
             OR sql LIKE 'CREATE VIRTUAL%'",
            [],
            |row| row.get(0),
        )
        .map_err(|_| DAMAGED.to_string())?;
    if version == 0 || odd > 0 {
        return Err(DAMAGED.into());
    }
    drop(conn);
    let store = Store::open(part).map_err(|_| DAMAGED.to_string())?;
    let games = games_of(store.connection(), "main", campaign).map_err(|_| DAMAGED.to_string())?;
    store.close().map_err(|err| err.1)?;
    Ok(games)
}

fn holds_a_game(part: &str, games: &[String]) -> Result<bool, String> {
    let store = Store::open(part)?;
    let found: i64 = store
        .connection()
        .query_row(
            &format!(
                "SELECT COUNT(*) FROM campaigns WHERE id IN ({})",
                holes(games.len())
            ),
            params_from_iter(games),
            |row| row.get(0),
        )
        .map_err(sql)?;
    Ok(found > 0)
}

/// A backup may name a game that another table plays. That one is not in the copy
/// made first, so it is not replaced.
fn refuse_another_table(
    conn: &Connection,
    schema: &str,
    game: &str,
    campaign: &str,
) -> Result<(), String> {
    let mine: bool = conn
        .query_row(
            &format!(
                "SELECT NOT EXISTS(SELECT 1 FROM {schema}.campaigns WHERE id=?1 AND scenario_id<>?2)
                 AND NOT EXISTS(SELECT 1 FROM {schema}.campaign_heads WHERE campaign_id=?1 AND slot<>?2)"
            ),
            [game, campaign],
            |row| row.get(0),
        )
        .map_err(sql)?;
    if mine {
        Ok(())
    } else {
        Err(
            "This backup holds a campaign that another table is playing, so nothing was restored."
                .into(),
        )
    }
}
