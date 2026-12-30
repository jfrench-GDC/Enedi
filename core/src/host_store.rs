//! Live host persistence on the campaign connection.
//!
//! [`Store::open`] keeps one SQLite handle. Snapshot save/load, transcripts,
//! heads, action rows, backup, and the procedure tables used by the live host
//! run on that handle. A nested host transaction joins the open write.

use crate::past_commands::{Past, Row};
use crate::store::Store;
use rusqlite::{params_from_iter, Connection, OptionalExtension, Transaction};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

pub fn create_base_schema(tx: &Transaction<'_>) -> Result<(), String> {
    tx.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS campaigns (
            id            TEXT PRIMARY KEY,
            scenario_id   TEXT NOT NULL,
            ruleset       TEXT NOT NULL,
            status        TEXT NOT NULL DEFAULT 'active',
            created_at    TEXT NOT NULL,
            updated_at    TEXT NOT NULL,
            current_location TEXT,
            objectives    TEXT NOT NULL DEFAULT '{}',
            runtime       TEXT
        );
        CREATE TABLE IF NOT EXISTS campaign_heads (
            slot        TEXT NOT NULL,
            scenario_id TEXT NOT NULL,
            campaign_id TEXT NOT NULL REFERENCES campaigns(id),
            PRIMARY KEY (slot, scenario_id)
        );
        CREATE TABLE IF NOT EXISTS table_transcripts (
            campaign_id TEXT PRIMARY KEY REFERENCES campaigns(id),
            contents TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS entities (
            id          TEXT NOT NULL,
            campaign_id TEXT NOT NULL,
            kind        TEXT NOT NULL,
            name        TEXT NOT NULL,
            data        TEXT NOT NULL DEFAULT '{}',
            PRIMARY KEY (id, campaign_id)
        );
        CREATE TABLE IF NOT EXISTS edges (
            campaign_id TEXT NOT NULL,
            src         TEXT NOT NULL,
            dst         TEXT NOT NULL,
            relation    TEXT NOT NULL,
            data        TEXT NOT NULL DEFAULT '{}',
            PRIMARY KEY (campaign_id, src, dst, relation)
        );
        CREATE TABLE IF NOT EXISTS facts (
            id          TEXT NOT NULL,
            campaign_id TEXT NOT NULL,
            kind        TEXT NOT NULL,
            text        TEXT NOT NULL,
            known_by    TEXT NOT NULL DEFAULT '[]',
            PRIMARY KEY (id, campaign_id)
        );
        CREATE TABLE IF NOT EXISTS roll_log (
            id          TEXT PRIMARY KEY,
            campaign_id TEXT NOT NULL,
            ts          TEXT NOT NULL,
            actor       TEXT NOT NULL,
            formula     TEXT NOT NULL,
            total       INTEGER NOT NULL,
            dice        TEXT NOT NULL DEFAULT '[]',
            modifier    INTEGER NOT NULL DEFAULT 0,
            purpose     TEXT NOT NULL DEFAULT '',
            outcome     TEXT
        );
        CREATE TABLE IF NOT EXISTS event_log (
            id          TEXT PRIMARY KEY,
            campaign_id TEXT NOT NULL,
            ts          TEXT NOT NULL,
            type        TEXT NOT NULL,
            payload     TEXT NOT NULL DEFAULT '{}'
        );
        CREATE TABLE IF NOT EXISTS utterances (
            id          TEXT PRIMARY KEY,
            campaign_id TEXT NOT NULL,
            ts          TEXT NOT NULL DEFAULT '',
            role        TEXT NOT NULL DEFAULT '',
            who         TEXT NOT NULL DEFAULT '',
            text        TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS scenario_versions (
            revision    TEXT PRIMARY KEY,
            scenario_id TEXT NOT NULL,
            captured_at TEXT NOT NULL,
            source      TEXT NOT NULL DEFAULT 'play',
            document    TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS action_log (
            campaign_id TEXT NOT NULL,
            seq         INTEGER NOT NULL,
            ts          TEXT NOT NULL,
            spec        TEXT NOT NULL,
            ok          INTEGER NOT NULL DEFAULT 1,
            error       TEXT,
            chooser     TEXT,
            state       TEXT,
            receipt     TEXT,
            PRIMARY KEY (campaign_id, seq)
        );
        "#,
    )
    .map_err(|err| err.to_string())?;
    ensure_base_columns(tx)
}

pub fn ensure_base_columns(tx: &Transaction<'_>) -> Result<(), String> {
    add_column_if_missing(tx, "campaigns", "procedure_state", "TEXT")?;
    add_column_if_missing(tx, "campaigns", "runtime", "TEXT")?;
    add_column_if_missing(
        tx,
        "campaigns",
        "play_source",
        "TEXT NOT NULL DEFAULT 'unknown'",
    )?;
    add_column_if_missing(tx, "campaigns", "scenario_revision", "TEXT")?;
    add_column_if_missing(tx, "campaigns", "seed", "INTEGER")?;
    add_column_if_missing(
        tx,
        "campaigns",
        "deterministic",
        "INTEGER NOT NULL DEFAULT 1",
    )?;
    add_column_if_missing(tx, "campaigns", "roller_state", "TEXT")?;
    add_column_if_missing(tx, "action_log", "state", "TEXT")?;
    add_column_if_missing(tx, "action_log", "receipt", "TEXT")?;
    Ok(())
}

pub fn ensure_host_procedure_columns(tx: &Transaction<'_>) -> Result<(), String> {
    add_column_if_missing(
        tx,
        "procedure_plans",
        "scenario_digest",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    add_column_if_missing(
        tx,
        "procedure_sessions",
        "claims",
        "TEXT NOT NULL DEFAULT '{}'",
    )?;
    add_column_if_missing(
        tx,
        "procedure_sessions",
        "effects",
        "TEXT NOT NULL DEFAULT '[]'",
    )?;
    add_column_if_missing(
        tx,
        "procedure_sessions",
        "epochs",
        "TEXT NOT NULL DEFAULT '{}'",
    )?;
    add_column_if_missing(tx, "procedure_commands", "seat", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(
        tx,
        "procedure_commands",
        "base_version",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    add_column_if_missing(
        tx,
        "procedure_commands",
        "outcome_version",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    add_column_if_missing(
        tx,
        "procedure_commands",
        "input",
        "TEXT NOT NULL DEFAULT '{}'",
    )?;
    add_column_if_missing(
        tx,
        "procedure_events",
        "event_type",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    add_column_if_missing(
        tx,
        "procedure_events",
        "lineage",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    add_column_if_missing(
        tx,
        "procedure_events",
        "causation",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    add_column_if_missing(
        tx,
        "procedure_events",
        "source_path",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    add_column_if_missing(
        tx,
        "procedure_events",
        "before_delta",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    add_column_if_missing(
        tx,
        "procedure_events",
        "after_delta",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    add_column_if_missing(tx, "procedure_events", "tape", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(
        tx,
        "procedure_outbox",
        "sequence",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    add_column_if_missing(
        tx,
        "procedure_outbox",
        "retry",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    Ok(())
}

fn add_column_if_missing(
    tx: &Connection,
    table: &str,
    column: &str,
    decl: &str,
) -> Result<(), String> {
    let mut stmt = tx
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| err.to_string())?;
    for row in rows {
        if row.map_err(|err| err.to_string())? == column {
            return Ok(());
        }
    }
    tx.execute(
        &format!("ALTER TABLE {table} ADD COLUMN {column} {decl}"),
        [],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn iso_now(conn: &Connection) -> Result<String, String> {
    conn.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ','now')", [], |row| {
        row.get(0)
    })
    .map_err(|err| err.to_string())
}

fn json_text(value: &Value) -> Result<String, String> {
    serde_json::to_string(value).map_err(|err| err.to_string())
}

fn in_key_order(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            keys.into_iter()
                .map(|key| (key.clone(), in_key_order(&map[key])))
                .collect::<Map<_, _>>()
                .into()
        }
        Value::Array(rows) => rows.iter().map(in_key_order).collect(),
        other => other.clone(),
    }
}

fn parse_json(raw: Option<String>, fallback: &str) -> Result<Value, String> {
    match raw {
        Some(text) if !text.is_empty() => {
            serde_json::from_str(&text).map_err(|err| err.to_string())
        }
        _ => serde_json::from_str(fallback).map_err(|err| err.to_string()),
    }
}

fn as_str<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

pub struct SeatedIdentity<'a> {
    pub campaign_id: &'a str,
    pub command_id: &'a str,
    pub kind: &'a str,
    pub digest: &'a str,
    pub result: &'a Value,
}

pub struct HostAction<'a> {
    pub campaign_id: &'a str,
    pub spec: &'a Value,
    pub ok: bool,
    pub error: Option<&'a str>,
    pub chooser: Option<&'a str>,
    pub state: Option<&'a Value>,
    pub receipt: Option<&'a Value>,
}

impl Store {
    pub fn begin_immediate(&mut self) -> Result<(), String> {
        if self.tx_hold == 0 {
            self.conn
                .execute_batch("BEGIN IMMEDIATE")
                .map_err(|err| err.to_string())?;
            note_native_write();
        }
        self.writer = Some(std::thread::current().id());
        self.tx_hold += 1;
        Ok(())
    }

    pub fn commit_hold(&mut self) -> Result<(), String> {
        if self.tx_hold > 0 {
            self.tx_hold -= 1;
        }
        if self.tx_hold == 0 && !self.conn.is_autocommit() {
            self.conn
                .execute_batch("COMMIT")
                .map_err(|err| err.to_string())?;
        }
        if self.tx_hold == 0 {
            self.writer = None;
        }
        Ok(())
    }

    pub fn rollback_hold(&mut self) -> Result<(), String> {
        self.tx_hold = 0;
        if !self.conn.is_autocommit() {
            self.conn
                .execute_batch("ROLLBACK")
                .map_err(|err| err.to_string())?;
        }
        self.writer = None;
        Ok(())
    }

    pub(crate) fn with_write<T>(
        &mut self,
        work: impl FnOnce(&Connection) -> Result<T, String>,
    ) -> Result<T, String> {
        let nested = self.tx_hold > 0;
        if !nested {
            self.conn
                .execute_batch("BEGIN IMMEDIATE")
                .map_err(|err| err.to_string())?;
            note_native_write();
        }
        match work(&self.conn) {
            Ok(value) => {
                if !nested {
                    self.conn
                        .execute_batch("COMMIT")
                        .map_err(|err| err.to_string())?;
                }
                Ok(value)
            }
            Err(err) => {
                if !nested {
                    let _ = self.conn.execute_batch("ROLLBACK");
                }
                Err(err)
            }
        }
    }

    pub fn save_snapshot(&mut self, campaign: &Value) -> Result<String, String> {
        let updated = iso_now(&self.conn)?;
        self.with_write(|conn| write_snapshot(conn, campaign, None, &updated))?;
        Ok(updated)
    }

    /// Save a campaign whose last saved state is `before`. Only the rows that
    /// differ are written, so a long game costs no more than a short one.
    pub fn save_changes(&mut self, before: &Value, campaign: &Value) -> Result<String, String> {
        let updated = iso_now(&self.conn)?;
        self.with_write(|conn| write_snapshot(conn, campaign, Some(before), &updated))?;
        Ok(updated)
    }

    /// Everything that has happened in a game, from its first event.
    pub fn event_log(&self, campaign_id: &str) -> Result<Value, String> {
        event_log(&self.conn, campaign_id)
    }

    pub fn load_snapshot(&self, campaign_id: &str) -> Result<Value, String> {
        load_snapshot(&self.conn, campaign_id, &self.path)
    }

    pub fn load_metadata(&self, campaign_id: &str) -> Result<Value, String> {
        load_metadata(&self.conn, campaign_id, &self.path)
    }

    pub fn campaign_head(&self, slot: &str, scenario_id: &str) -> Result<Option<String>, String> {
        self.conn
            .query_row(
                "SELECT campaign_id FROM campaign_heads WHERE slot=?1 AND scenario_id=?2",
                [slot, scenario_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| err.to_string())
    }

    pub fn set_campaign_head(
        &mut self,
        slot: &str,
        scenario_id: &str,
        campaign_id: &str,
    ) -> Result<(), String> {
        self.with_write(|conn| {
            conn.execute(
                "INSERT INTO campaign_heads (slot, scenario_id, campaign_id) VALUES (?1, ?2, ?3)
                 ON CONFLICT(slot, scenario_id) DO UPDATE SET campaign_id=excluded.campaign_id",
                [slot, scenario_id, campaign_id],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn read_transcript(&self, campaign_id: &str) -> Result<Option<String>, String> {
        self.conn
            .query_row(
                "SELECT contents FROM table_transcripts WHERE campaign_id=?1",
                [campaign_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| err.to_string())
    }

    pub fn save_transcript(&mut self, campaign_id: &str, contents: &str) -> Result<(), String> {
        self.with_write(|conn| write_transcript(conn, campaign_id, contents))
    }

    pub fn load_session_host(&self, campaign_id: &str) -> Result<Option<String>, String> {
        let state: Option<String> = self
            .conn
            .query_row(
                "SELECT state FROM session_host WHERE campaign_id=?1",
                [campaign_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| err.to_string())?;
        let past = past_commands(&self.conn, campaign_id)?;
        let Some(text) = state else {
            return Ok(None);
        };
        if past.is_empty() {
            return Ok(Some(text));
        }
        let mut state: Value = serde_json::from_str(&text).map_err(|err| err.to_string())?;
        past.join(&mut state);
        Ok(Some(state.to_string()))
    }

    /// Save a table after one request: its state without the commands it settled
    /// before, and the rows about commands that are new.
    pub fn save_session_step(
        &mut self,
        campaign_id: &str,
        state: &Value,
        news: &[Row],
    ) -> Result<(), String> {
        self.with_write(|conn| {
            write_session_state(conn, campaign_id, &state.to_string())?;
            for (kind, id, row) in news {
                write_past_command(conn, campaign_id, (kind, id, row))?;
            }
            Ok(())
        })
    }

    /// The tables this file holds that keep their commands one row each.
    pub(crate) fn hosted_campaigns(&self) -> Result<Vec<String>, String> {
        if !holds_past_commands(&self.conn)? {
            return Ok(Vec::new());
        }
        self.texts(
            "SELECT DISTINCT campaign_id FROM session_command WHERE kind NOT LIKE 'memory:%'",
            &[],
        )
    }

    /// The ids of the commands a table settled, in order.
    pub(crate) fn settled_commands(&self, campaign_id: &str) -> Result<Vec<String>, String> {
        self.texts(
            "SELECT id FROM session_command WHERE campaign_id=?1 AND kind='receipts' ORDER BY rowid",
            &[campaign_id],
        )
    }

    /// The ids of the commands whose history is already written out.
    pub(crate) fn told_commands(&self, campaign_id: &str) -> Result<Vec<String>, String> {
        self.texts(
            "SELECT COALESCE(json_extract(receipt, '$.id'), '') FROM action_log
             WHERE campaign_id=?1 ORDER BY seq",
            &[campaign_id],
        )
    }

    fn texts(&self, sql: &str, given: &[&str]) -> Result<Vec<String>, String> {
        let mut stmt = self.conn.prepare(sql).map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(given), |row| row.get(0))
            .map_err(|err| err.to_string())?;
        rows.collect::<Result<_, _>>()
            .map_err(|err| err.to_string())
    }

    /// Write out what a table did after its first `known` commands, and where it stands.
    pub(crate) fn write_history(
        &mut self,
        campaign_id: &str,
        campaign: &Value,
        known: usize,
    ) -> Result<(), String> {
        self.with_write(|conn| {
            ensure_past_commands(conn)?;
            if known == 0 {
                for table in ["action_log", "event_log", "roll_log"] {
                    conn.execute(
                        &format!("DELETE FROM {table} WHERE campaign_id=?1"),
                        [campaign_id],
                    )
                    .map_err(|err| err.to_string())?;
                }
            }
            let mut stmt = conn
                .prepare(
                    "SELECT id, body, COALESCE(at, '') FROM session_command
                     WHERE campaign_id=?1 AND kind='receipts' ORDER BY rowid LIMIT -1 OFFSET ?2",
                )
                .map_err(|err| err.to_string())?;
            let mut rows = stmt
                .query(rusqlite::params![campaign_id, known as i64])
                .map_err(|err| err.to_string())?;
            let mut last = String::new();
            let mut seq = known;
            while let Some(row) = rows.next().map_err(|err| err.to_string())? {
                let read = |at: usize| row.get::<_, String>(at).map_err(|err| err.to_string());
                let receipt: Value =
                    serde_json::from_str(&read(1)?).map_err(|err| err.to_string())?;
                last = read(2)?;
                seq += 1;
                let told = crate::book_history::told(&receipt);
                write_told(conn, campaign_id, seq, &read(0)?, &last, &told, None)?;
            }
            conn.execute(
                "UPDATE campaigns SET status=?2, current_location=?3, objectives=?4,
                    play_source=CASE WHEN play_source='unknown' THEN 'human' ELSE play_source END,
                    deterministic=CASE WHEN seed IS NULL THEN 0 ELSE deterministic END,
                    updated_at=CASE WHEN ?5='' THEN updated_at ELSE ?5 END
                 WHERE id=?1",
                rusqlite::params![
                    campaign_id,
                    campaign["status"].as_str().unwrap_or("active"),
                    campaign["current_location"].as_str(),
                    json_text(&crate::book_history::aims(campaign))?,
                    last,
                ],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    /// Keep a playtest: the campaign as it ended, and each command with what came of it.
    pub(crate) fn save_playtest(
        &mut self,
        campaign: &Value,
        steps: &[crate::book_playtest::Step],
    ) -> Result<(), String> {
        let id = as_str(campaign, "id");
        self.with_write(|conn| {
            let now = iso_now(conn)?;
            write_snapshot(conn, campaign, None, &now)?;
            for (at, step) in steps.iter().enumerate() {
                write_told(conn, id, at + 1, &step.id, &now, &step.told, Some(step))?;
            }
            Ok(())
        })
    }

    pub fn save_session_host(&mut self, campaign_id: &str, state: &str) -> Result<(), String> {
        self.save_session_host_with_crash(campaign_id, state, None)
    }

    pub fn save_session_host_with_crash(
        &mut self,
        campaign_id: &str,
        state: &str,
        crash_after: Option<&str>,
    ) -> Result<(), String> {
        let mut slim: Value = serde_json::from_str(state).unwrap_or_default();
        let past = Past::split(&mut slim);
        self.with_write(|conn| {
            if past.is_empty() {
                write_session_state(conn, campaign_id, state)?;
            } else {
                write_session_state(conn, campaign_id, &slim.to_string())?;
            }
            let hours = settled_at(conn, campaign_id)?;
            clear_past_commands(conn, campaign_id)?;
            for row in past.rows() {
                write_past_command(conn, campaign_id, row)?;
            }
            for (kind, id, at) in hours {
                conn.execute(
                    "UPDATE session_command SET at=?4 WHERE campaign_id=?1 AND kind=?2 AND id=?3",
                    [campaign_id, &kind, &id, &at],
                )
                .map_err(|err| err.to_string())?;
            }
            if crash_after == Some("session") {
                hold_crash_if_asked("session");
                return Err("crash after session write".into());
            }
            Ok(())
        })
    }

    /// Drop saved presence for one campaign. The campaign snapshot stays.
    pub fn clear_session_host(&mut self, campaign_id: &str) -> Result<(), String> {
        self.with_write(|conn| {
            conn.execute(
                "DELETE FROM session_host WHERE campaign_id=?1",
                [campaign_id],
            )
            .map_err(|err| err.to_string())?;
            clear_past_commands(conn, campaign_id)?;
            Ok(())
        })
    }

    pub fn list_scenario_versions(&self, scenario_id: &str) -> Result<Vec<Value>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT revision, scenario_id, captured_at, source
                 FROM scenario_versions WHERE scenario_id=?1 ORDER BY captured_at DESC",
            )
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map([scenario_id], |row| {
                Ok(json!({
                    "revision": row.get::<_, String>(0)?,
                    "scenario_id": row.get::<_, String>(1)?,
                    "captured_at": row.get::<_, String>(2)?,
                    "source": row.get::<_, String>(3)?,
                }))
            })
            .map_err(|err| err.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| err.to_string())?);
        }
        Ok(out)
    }

    pub fn append_host_action(&mut self, action: HostAction<'_>) -> Result<i64, String> {
        self.with_write(|conn| append_host_action(conn, action))
    }

    pub fn commit_receipt_and_identity(
        &mut self,
        action: HostAction<'_>,
        identity: Option<SeatedIdentity<'_>>,
        crash_after: Option<&str>,
    ) -> Result<i64, String> {
        self.with_write(|conn| {
            let seq = append_host_action(conn, action)?;
            if crash_after == Some("receipt") {
                hold_crash_if_asked("receipt");
                return Err("crash after receipt write".into());
            }
            if let Some(identity) = identity {
                remember_seated_on(conn, identity)?;
            }
            if crash_after == Some("identity") {
                hold_crash_if_asked("identity");
                return Err("crash after identity write".into());
            }
            Ok(seq)
        })
    }

    pub fn commit_host_outcome(
        &mut self,
        campaign: &Value,
        action: HostAction<'_>,
    ) -> Result<i64, String> {
        self.commit_host_outcome_with_identity(campaign, action, None, None)
    }

    pub fn commit_host_outcome_with_identity(
        &mut self,
        campaign: &Value,
        action: HostAction<'_>,
        identity: Option<SeatedIdentity<'_>>,
        crash_after: Option<&str>,
    ) -> Result<i64, String> {
        let updated = iso_now(&self.conn)?;
        self.with_write(|conn| {
            write_snapshot(conn, campaign, None, &updated)?;
            if crash_after == Some("campaign") {
                hold_crash_if_asked("campaign");
                return Err("crash after campaign write".into());
            }
            let seq = append_host_action(conn, action)?;
            if crash_after == Some("receipt") {
                hold_crash_if_asked("receipt");
                return Err("crash after receipt write".into());
            }
            if let Some(identity) = identity {
                remember_seated_on(conn, identity)?;
            }
            if crash_after == Some("identity") {
                hold_crash_if_asked("identity");
                return Err("crash after identity write".into());
            }
            Ok(seq)
        })
    }

    pub fn roll_rows(&self, campaign_id: &str) -> Result<Vec<Value>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, ts, actor, formula, total, dice, modifier, purpose, outcome
                 FROM roll_log WHERE campaign_id=?1 ORDER BY rowid",
            )
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map([campaign_id], |row| {
                let dice_raw: Option<String> = row.get(5)?;
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "ts": row.get::<_, String>(1)?,
                    "actor": row.get::<_, String>(2)?,
                    "formula": row.get::<_, String>(3)?,
                    "total": row.get::<_, i64>(4)?,
                    "dice": parse_json(dice_raw, "[]").unwrap_or_else(|_| json!([])),
                    "modifier": row.get::<_, i64>(6)?,
                    "purpose": row.get::<_, String>(7)?,
                    "outcome": row.get::<_, Option<String>>(8)?,
                }))
            })
            .map_err(|err| err.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| err.to_string())?);
        }
        Ok(out)
    }

    pub fn backup_to(&self, dest_path: &str) -> Result<i32, String> {
        if self.path == ":memory:" {
            return Err("Cannot file-backup an in-memory store".into());
        }
        let mut dest = Connection::open(dest_path).map_err(|err| err.to_string())?;
        dest.busy_timeout(Duration::from_millis(250))
            .map_err(|err| err.to_string())?;
        if self.conn.is_autocommit() {
            let backup = rusqlite::backup::Backup::new(&self.conn, &mut dest)
                .map_err(|err| err.to_string())?;
            backup
                .run_to_completion(5, Duration::from_millis(50), None)
                .map_err(|err| err.to_string())?;
        } else {
            // An open write must stay uncommitted. A reader copies the last
            // committed snapshot without taking the live writer's lock.
            let reader =
                Connection::open_with_flags(&self.path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .map_err(|err| err.to_string())?;
            reader
                .busy_timeout(Duration::from_millis(250))
                .map_err(|err| err.to_string())?;
            let backup =
                rusqlite::backup::Backup::new(&reader, &mut dest).map_err(|err| err.to_string())?;
            backup
                .run_to_completion(5, Duration::from_millis(50), None)
                .map_err(|err| err.to_string())?;
        }
        drop(dest);
        let (integrity, version) = probe_sqlite_file(dest_path)?;
        if integrity != "ok" {
            return Err(format!("Backup integrity check failed: {integrity}"));
        }
        Ok(version)
    }

    pub fn execute_sql(&self, sql: &str, params: &[Value]) -> Result<Value, String> {
        execute_sql(&self.conn, sql, params)
    }

    pub fn execute_script(&self, sql: &str) -> Result<(), String> {
        let _ = sql;
        Err("Python SQL cannot write a live campaign".into())
    }

    pub fn rewrite_action_state(
        &mut self,
        campaign_id: &str,
        seq: i64,
        state: &Value,
    ) -> Result<(), String> {
        let payload = json_text(state)?;
        self.with_write(|conn| {
            conn.execute(
                "UPDATE action_log SET state=?1 WHERE campaign_id=?2 AND seq=?3",
                rusqlite::params![payload, campaign_id, seq],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    /// Replace a waiting_roll log row with the finished command, then store its id.
    pub fn finish_waiting_step(
        &mut self,
        campaign_id: &str,
        seq: i64,
        spec: &Value,
        state: Option<&Value>,
        receipt: Option<&Value>,
        identity: Option<SeatedIdentity<'_>>,
    ) -> Result<(), String> {
        self.finish_waiting_step_with_crash(campaign_id, seq, spec, state, receipt, identity, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn finish_waiting_step_with_crash(
        &mut self,
        campaign_id: &str,
        seq: i64,
        spec: &Value,
        state: Option<&Value>,
        receipt: Option<&Value>,
        identity: Option<SeatedIdentity<'_>>,
        crash_after: Option<&str>,
    ) -> Result<(), String> {
        let spec_text = json_text(spec)?;
        let state_text = match state {
            Some(value) => Some(json_text(value)?),
            None => None,
        };
        let receipt_text = match receipt {
            Some(value) => Some(json_text(value)?),
            None => None,
        };
        self.with_write(|conn| {
            let changed = conn
                .execute(
                    "UPDATE action_log SET spec=?1, state=?2, receipt=?3, ok=1, error=NULL
                     WHERE campaign_id=?4 AND seq=?5",
                    rusqlite::params![spec_text, state_text, receipt_text, campaign_id, seq],
                )
                .map_err(|err| err.to_string())?;
            if changed != 1 {
                return Err("waiting interruption is missing from the action log".into());
            }
            if crash_after == Some("waiting") {
                hold_crash_if_asked("waiting");
                return Err("crash after waiting write".into());
            }
            if let Some(identity) = identity {
                remember_seated_on(conn, identity)?;
            }
            if crash_after == Some("identity") {
                hold_crash_if_asked("identity");
                return Err("crash after identity write".into());
            }
            Ok(())
        })
    }

    pub fn install_abort_trigger(&mut self, table: &str, message: &str) -> Result<(), String> {
        if table.is_empty()
            || !table
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        {
            return Err("trigger table is not a simple name".into());
        }
        let trigger = format!("reject_{table}");
        let sql = format!(
            "CREATE TRIGGER {trigger} BEFORE INSERT ON {table}
             BEGIN SELECT RAISE(ABORT, {}); END",
            sql_quote(message)
        );
        self.with_write(|conn| conn.execute_batch(&sql).map_err(|err| err.to_string()))
    }

    pub fn import_campaign(&mut self, campaign: &Value) -> Result<String, String> {
        self.save_snapshot(campaign)
    }

    pub fn pin_plan(&mut self, published: &Value, scenario_digest: &str) -> Result<(), String> {
        self.with_write(|conn| pin_plan(conn, published, scenario_digest))
    }

    pub fn commit_campaign_segment(
        &mut self,
        campaign_id: &str,
        session_row: &Value,
        command_row: &Value,
        events: &[Value],
        crash: bool,
    ) -> Result<String, String> {
        self.with_write(|conn| {
            commit_campaign_segment(conn, campaign_id, session_row, command_row, events, crash)
        })
    }

    pub fn archive_put_plan(&mut self, published: &Value) -> Result<(), String> {
        self.pin_plan(published, "")
    }

    pub fn archive_plan_document(&self, digest: &str) -> Result<Option<Value>, String> {
        crate::archive::plan_document_conn(&self.conn, digest)
    }

    pub fn archive_note_command(
        &mut self,
        campaign_id: &str,
        command_row: &Value,
    ) -> Result<(), String> {
        self.with_write(|conn| note_host_command(conn, campaign_id, command_row))
    }

    pub fn archive_command(
        &self,
        campaign_id: &str,
        command_id: &str,
    ) -> Result<Option<Value>, String> {
        host_command(&self.conn, campaign_id, command_id)
    }

    pub fn archive_seed_session(
        &mut self,
        campaign_id: &str,
        digest: &str,
        executor: &str,
        budgets: &Value,
    ) -> Result<(), String> {
        self.with_write(|conn| {
            conn.execute(
                "INSERT INTO procedure_sessions
                 (campaign_id, digest, sequence, phase, session, random_state, budgets, executor)
                 VALUES (?1, ?2, 1, 'completed', '{}', '{}', ?3, ?4)",
                rusqlite::params![campaign_id, digest, json_text(budgets)?, executor],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn archive_put_session(
        &mut self,
        campaign_id: &str,
        session_row: &Value,
    ) -> Result<(), String> {
        self.with_write(|conn| crate::archive::put_session(conn, campaign_id, session_row))
    }

    pub fn archive_session(&self, campaign_id: &str) -> Result<Option<Value>, String> {
        host_session(&self.conn, campaign_id)
    }

    pub fn archive_events(&self, campaign_id: &str, seq: i64) -> Result<Vec<Value>, String> {
        crate::archive::events_conn(&self.conn, campaign_id, seq)
    }

    pub fn archive_commands_of_kind(
        &self,
        campaign_id: &str,
        kind: &str,
    ) -> Result<Vec<Value>, String> {
        crate::archive::commands_of_kind_conn(&self.conn, campaign_id, kind)
    }

    pub fn campaign_seed(&self, campaign_id: &str) -> Result<Option<i64>, String> {
        self.conn
            .query_row(
                "SELECT seed FROM campaigns WHERE id = ?1",
                [campaign_id],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()
            .map_err(|err| err.to_string())
            .map(|value| value.flatten())
    }

    pub fn archive_commit_turn(
        &mut self,
        campaign_id: &str,
        session_row: &Value,
        command_row: &Value,
        events: &[Value],
        pending: Option<&Value>,
        crash: bool,
    ) -> Result<(), String> {
        self.with_write(|conn| {
            host_commit_turn(
                conn,
                campaign_id,
                session_row,
                command_row,
                events,
                pending,
                crash,
            )
        })
    }

    pub fn archive_acknowledge(&mut self, event_id: &str, sink: &str) -> Result<String, String> {
        self.with_write(|conn| {
            conn.execute(
                "UPDATE procedure_outbox SET state = 'acked' WHERE event_id = ?1 AND sink = ?2",
                [event_id, sink],
            )
            .map_err(|err| err.to_string())?;
            conn.query_row(
                "SELECT state FROM procedure_outbox WHERE event_id = ?1 AND sink = ?2",
                [event_id, sink],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| err.to_string())
            .map(|value| value.unwrap_or_default())
        })
    }

    pub fn archive_counts(&self) -> Result<Value, String> {
        let count = |table: &str| -> Result<i64, String> {
            self.conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .map_err(|err| err.to_string())
        };
        Ok(json!({
            "plans": count("procedure_plans")?,
            "sessions": count("procedure_sessions")?,
            "commands": count("procedure_commands")?,
            "events": count("procedure_events")?,
            "outbox": count("procedure_outbox")?,
        }))
    }
}

fn write_transcript(conn: &Connection, campaign_id: &str, contents: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO table_transcripts (campaign_id, contents) VALUES (?1, ?2)
         ON CONFLICT(campaign_id) DO UPDATE SET contents=excluded.contents",
        [campaign_id, contents],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn write_snapshot(
    conn: &Connection,
    campaign: &Value,
    before: Option<&Value>,
    updated_at: &str,
) -> Result<(), String> {
    let id = campaign
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "campaign id missing".to_string())?;
    let runtime = match campaign.get("runtime") {
        Some(Value::Null) | None => None,
        // The pin is compared as text, so both hosts write its keys in one order.
        Some(value) => Some(json_text(&in_key_order(value))?),
    };
    let play_source = campaign
        .get("play_source")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let scenario_revision = campaign.get("scenario_revision").and_then(Value::as_str);
    let seed = campaign.get("seed").and_then(Value::as_i64);
    let deterministic = if campaign
        .get("deterministic")
        .and_then(Value::as_bool)
        .unwrap_or(true)
    {
        1
    } else {
        0
    };
    let created_at = campaign
        .get("created_at")
        .and_then(Value::as_str)
        .unwrap_or(updated_at);
    let changed = conn
        .execute(
            "INSERT INTO campaigns
             (id, scenario_id, ruleset, status, created_at, updated_at, current_location,
              objectives, runtime, play_source, scenario_revision, seed, deterministic)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
             ON CONFLICT(id) DO UPDATE SET
               status=excluded.status, updated_at=excluded.updated_at,
               current_location=excluded.current_location, objectives=excluded.objectives,
               play_source=COALESCE(excluded.play_source, campaigns.play_source),
               scenario_revision=COALESCE(excluded.scenario_revision, campaigns.scenario_revision),
               seed=COALESCE(excluded.seed, campaigns.seed),
               deterministic=excluded.deterministic
             WHERE campaigns.ruleset = excluded.ruleset
               AND campaigns.runtime IS excluded.runtime",
            rusqlite::params![
                id,
                as_str(campaign, "scenario_id"),
                as_str(campaign, "ruleset"),
                campaign
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("active"),
                created_at,
                updated_at,
                campaign.get("current_location").and_then(Value::as_str),
                json_text(campaign.get("objectives").unwrap_or(&json!({})))?,
                runtime,
                play_source,
                scenario_revision,
                seed,
                deterministic,
            ],
        )
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err("An existing campaign's ruleset and pinned runtime cannot change".into());
    }
    let procedure = campaign
        .get("procedure_state")
        .cloned()
        .unwrap_or_else(|| json!({}));
    // Check and kernel campaigns also keep a waiting_roll pause here. Write the
    // object even when it is empty so a finished interruption cannot reload.
    conn.execute(
        "UPDATE campaigns SET procedure_state = ?1 WHERE id = ?2",
        rusqlite::params![json_text(&procedure)?, id],
    )
    .map_err(|err| err.to_string())?;
    if let Some(roller) = campaign.get("roller_state") {
        if !roller.is_null() {
            conn.execute(
                "UPDATE campaigns SET roller_state = ?1 WHERE id = ?2",
                rusqlite::params![json_text(roller)?, id],
            )
            .map_err(|err| err.to_string())?;
        }
    }
    write_graph(conn, campaign, before)?;
    if let Some(transcript) = campaign.get("transcript").and_then(Value::as_str) {
        write_transcript(conn, id, transcript)?;
    }
    if let Some(slot) = campaign.get("head_slot").and_then(Value::as_str) {
        conn.execute(
            "INSERT INTO campaign_heads (slot, scenario_id, campaign_id) VALUES (?1, ?2, ?3)
             ON CONFLICT(slot, scenario_id) DO UPDATE SET campaign_id=excluded.campaign_id",
            [slot, as_str(campaign, "scenario_id"), id],
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(())
}

fn write_session_state(conn: &Connection, campaign_id: &str, state: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO session_host (campaign_id, state) VALUES (?1, ?2)
         ON CONFLICT(campaign_id) DO UPDATE SET state=excluded.state",
        [campaign_id, state],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

/// A save from before settled commands had their own rows has no such table.
fn holds_past_commands(conn: &Connection) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='session_command')",
        [],
        |row| row.get(0),
    )
    .map_err(|err| err.to_string())
}

fn past_commands(conn: &Connection, campaign_id: &str) -> Result<Past, String> {
    let mut past = Past::default();
    if !holds_past_commands(conn)? {
        return Ok(past);
    }
    let mut stmt = conn
        .prepare("SELECT kind, id, body FROM session_command WHERE campaign_id=?1 ORDER BY rowid")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([campaign_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get::<_, String>(2)?))
        })
        .map_err(|err| err.to_string())?;
    for row in rows {
        let (kind, id, body) = row.map_err(|err| err.to_string())?;
        let body = serde_json::from_str(&body).map_err(|err| err.to_string())?;
        past.insert((kind, id, body));
    }
    Ok(past)
}

pub(crate) fn ensure_past_commands(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS session_command (
             campaign_id TEXT NOT NULL,
             kind TEXT NOT NULL,
             id TEXT NOT NULL,
             body TEXT NOT NULL,
             at TEXT,
             PRIMARY KEY (campaign_id, kind, id)
         )",
    )
    .map_err(|err| err.to_string())?;
    add_column_if_missing(conn, "session_command", "at", "TEXT")
}

fn write_past_command(
    conn: &Connection,
    campaign_id: &str,
    (kind, id, body): (&str, &str, &Value),
) -> Result<(), String> {
    ensure_past_commands(conn)?;
    conn.execute(
        "INSERT INTO session_command (campaign_id, kind, id, body, at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(campaign_id, kind, id) DO UPDATE SET body=excluded.body",
        rusqlite::params![campaign_id, kind, id, json_text(body)?, iso_now(conn)?],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

/// One command in the logs that Stats reads.
fn write_told(
    conn: &Connection,
    campaign_id: &str,
    seq: usize,
    command: &str,
    at: &str,
    told: &crate::book_history::Told,
    tried: Option<&crate::book_playtest::Step>,
) -> Result<(), String> {
    let failed = |err: rusqlite::Error| err.to_string();
    let error = tried.and_then(|step| step.error.as_deref());
    conn.execute(
        "INSERT INTO action_log (campaign_id, seq, ts, spec, ok, error, chooser, state, receipt)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        rusqlite::params![
            campaign_id,
            seq as i64,
            at,
            json_text(&told.spec)?,
            i64::from(error.is_none()),
            error,
            tried.map(|_| "heuristic"),
            tried.map(|step| json_text(&step.state)).transpose()?,
            json_text(&json!({"id": command}))?,
        ],
    )
    .map_err(failed)?;
    for (n, event) in told.events.iter().enumerate() {
        conn.execute(
            "INSERT INTO event_log (id, campaign_id, ts, type, payload) VALUES (?1,?2,?3,?4,?5)",
            rusqlite::params![
                format!("{campaign_id}:{seq}:{n}"),
                campaign_id,
                at,
                as_str(event, "type"),
                json_text(&event["payload"])?,
            ],
        )
        .map_err(failed)?;
    }
    for (n, roll) in told.rolls.iter().enumerate() {
        conn.execute(
            "INSERT INTO roll_log
             (id, campaign_id, ts, actor, formula, total, dice, modifier, purpose, outcome)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            rusqlite::params![
                format!("{campaign_id}:{seq}:{n}"),
                campaign_id,
                at,
                as_str(roll, "actor"),
                as_str(roll, "formula"),
                roll["total"].as_i64(),
                json_text(&roll["dice"])?,
                roll["modifier"].as_i64(),
                as_str(roll, "purpose"),
                roll["outcome"].as_str(),
            ],
        )
        .map_err(failed)?;
    }
    Ok(())
}

/// When each settled command was saved, for the rows that say so.
fn settled_at(
    conn: &Connection,
    campaign_id: &str,
) -> Result<Vec<(String, String, String)>, String> {
    if !holds_past_commands(conn)? {
        return Ok(Vec::new());
    }
    ensure_past_commands(conn)?;
    let mut stmt = conn
        .prepare("SELECT kind, id, at FROM session_command WHERE campaign_id=?1 AND at IS NOT NULL")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([campaign_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .map_err(|err| err.to_string())?;
    rows.collect::<Result<_, _>>()
        .map_err(|err| err.to_string())
}

fn clear_past_commands(conn: &Connection, campaign_id: &str) -> Result<(), String> {
    if holds_past_commands(conn)? {
        conn.execute(
            "DELETE FROM session_command WHERE campaign_id=?1",
            [campaign_id],
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// The rows of one list that were saved last, by what names each of them.
fn saved_rows<'a, K: Eq + std::hash::Hash>(
    before: Option<&'a Value>,
    list: &str,
    key: impl Fn(&'a Value) -> K,
) -> HashMap<K, &'a Value> {
    before
        .and_then(|before| before.get(list))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| (key(row), row))
        .collect()
}

fn edge_key(edge: &Value) -> (&str, &str, &str) {
    (
        as_str(edge, "src"),
        as_str(edge, "dst"),
        as_str(edge, "relation"),
    )
}

fn row_id(row: &Value) -> &str {
    as_str(row, "id")
}

/// Write the lists of a campaign. `before` is what the store already holds of it,
/// and a row that is the same there is left alone.
fn write_graph(conn: &Connection, campaign: &Value, before: Option<&Value>) -> Result<(), String> {
    let id = as_str(campaign, "id");
    let entities = campaign
        .get("entities")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let kept = before.and_then(|before| before["entities"].as_object());
    for (entity_id, entity) in &entities {
        if kept.is_some_and(|kept| kept.get(entity_id) == Some(entity)) {
            continue;
        }
        conn.execute(
            "INSERT INTO entities (id, campaign_id, kind, name, data)
             VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(id, campaign_id) DO UPDATE SET
               kind=excluded.kind, name=excluded.name, data=excluded.data",
            rusqlite::params![
                entity_id,
                id,
                as_str(entity, "kind"),
                as_str(entity, "name"),
                json_text(entity.get("data").unwrap_or(&json!({})))?,
            ],
        )
        .map_err(|err| err.to_string())?;
    }
    let edges = campaign
        .get("edges")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let kept = saved_rows(before, "edges", edge_key);
    for edge in &edges {
        if kept.get(&edge_key(edge)) == Some(&edge) {
            continue;
        }
        conn.execute(
            "INSERT INTO edges (campaign_id, src, dst, relation, data)
             VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(campaign_id, src, dst, relation)
             DO UPDATE SET data=excluded.data",
            rusqlite::params![
                id,
                as_str(edge, "src"),
                as_str(edge, "dst"),
                as_str(edge, "relation"),
                json_text(edge.get("data").unwrap_or(&json!({})))?,
            ],
        )
        .map_err(|err| err.to_string())?;
    }
    let facts = campaign
        .get("facts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let kept = saved_rows(before, "facts", row_id);
    for fact in &facts {
        if kept.get(row_id(fact)) == Some(&fact) {
            continue;
        }
        conn.execute(
            "INSERT INTO facts (id, campaign_id, kind, text, known_by)
             VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(id, campaign_id) DO UPDATE SET
               kind=excluded.kind, text=excluded.text, known_by=excluded.known_by",
            rusqlite::params![
                as_str(fact, "id"),
                id,
                as_str(fact, "kind"),
                as_str(fact, "text"),
                json_text(fact.get("known_by").unwrap_or(&json!([])))?,
            ],
        )
        .map_err(|err| err.to_string())?;
    }
    let live_ids: HashSet<&str> = entities.keys().map(String::as_str).collect();
    delete_missing_ids(conn, "entities", id, &live_ids)?;
    let live_edges: HashSet<_> = edges.iter().map(edge_key).collect();
    let mut stmt = conn
        .prepare("SELECT src, dst, relation FROM edges WHERE campaign_id=?1")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|err| err.to_string())?;
    let mut stale = Vec::new();
    for row in rows {
        let key = row.map_err(|err| err.to_string())?;
        if !live_edges.contains(&(key.0.as_str(), key.1.as_str(), key.2.as_str())) {
            stale.push(key);
        }
    }
    drop(stmt);
    for (src, dst, relation) in stale {
        conn.execute(
            "DELETE FROM edges WHERE campaign_id=?1 AND src=?2 AND dst=?3 AND relation=?4",
            rusqlite::params![id, src, dst, relation],
        )
        .map_err(|err| err.to_string())?;
    }
    let live_facts: HashSet<&str> = facts.iter().map(row_id).collect();
    delete_missing_ids(conn, "facts", id, &live_facts)?;

    if let Some(rolls) = campaign.get("roll_log").and_then(Value::as_array) {
        let kept = saved_rows(before, "roll_log", row_id);
        for roll in rolls {
            if kept.get(row_id(roll)) == Some(&roll) {
                continue;
            }
            conn.execute(
                "INSERT INTO roll_log
                 (id, campaign_id, ts, actor, formula, total, dice, modifier, purpose, outcome)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
                 ON CONFLICT(id) DO UPDATE SET
                   outcome=excluded.outcome, total=excluded.total, dice=excluded.dice,
                   modifier=excluded.modifier, purpose=excluded.purpose",
                rusqlite::params![
                    as_str(roll, "id"),
                    id,
                    as_str(roll, "ts"),
                    as_str(roll, "actor"),
                    as_str(roll, "formula"),
                    roll.get("total").and_then(Value::as_i64).unwrap_or(0),
                    json_text(roll.get("dice").unwrap_or(&json!([])))?,
                    roll.get("modifier").and_then(Value::as_i64).unwrap_or(0),
                    as_str(roll, "purpose"),
                    roll.get("outcome").and_then(Value::as_str),
                ],
            )
            .map_err(|err| err.to_string())?;
        }
    }
    if let Some(events) = campaign.get("event_log").and_then(Value::as_array) {
        let kept = saved_rows(before, "event_log", row_id);
        for event in events {
            if kept.contains_key(row_id(event)) {
                continue;
            }
            conn.execute(
                "INSERT OR IGNORE INTO event_log (id, campaign_id, ts, type, payload)
                 VALUES (?1,?2,?3,?4,?5)",
                rusqlite::params![
                    as_str(event, "id"),
                    id,
                    as_str(event, "ts"),
                    as_str(event, "type"),
                    json_text(event.get("payload").unwrap_or(&json!({})))?,
                ],
            )
            .map_err(|err| err.to_string())?;
        }
    }
    if before.is_some_and(|before| before.get("utterances") == campaign.get("utterances")) {
        return Ok(());
    }
    conn.execute("DELETE FROM utterances WHERE campaign_id=?1", [id])
        .map_err(|err| err.to_string())?;
    if let Some(utterances) = campaign.get("utterances").and_then(Value::as_array) {
        for utterance in utterances {
            let uid = as_str(utterance, "id").trim();
            if uid.is_empty() {
                continue;
            }
            let text = as_str(utterance, "text");
            let clipped: String = text.chars().take(2000).collect();
            conn.execute(
                "INSERT INTO utterances (id, campaign_id, ts, role, who, text)
                 VALUES (?1,?2,?3,?4,?5,?6)
                 ON CONFLICT(id) DO UPDATE SET
                   ts=excluded.ts, role=excluded.role, who=excluded.who, text=excluded.text,
                   campaign_id=excluded.campaign_id",
                rusqlite::params![
                    uid,
                    id,
                    as_str(utterance, "ts"),
                    as_str(utterance, "role"),
                    as_str(utterance, "who"),
                    clipped,
                ],
            )
            .map_err(|err| err.to_string())?;
        }
    }
    Ok(())
}

fn delete_missing_ids(
    conn: &Connection,
    table: &str,
    campaign_id: &str,
    live: &HashSet<&str>,
) -> Result<(), String> {
    let mut stmt = conn
        .prepare(&format!("SELECT id FROM {table} WHERE campaign_id=?1"))
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([campaign_id], |row| row.get::<_, String>(0))
        .map_err(|err| err.to_string())?;
    let mut stale = Vec::new();
    for row in rows {
        let found = row.map_err(|err| err.to_string())?;
        if !live.contains(found.as_str()) {
            stale.push(found);
        }
    }
    drop(stmt);
    for found in stale {
        conn.execute(
            &format!("DELETE FROM {table} WHERE campaign_id=?1 AND id=?2"),
            rusqlite::params![campaign_id, found],
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(())
}

fn load_metadata(conn: &Connection, campaign_id: &str, path: &str) -> Result<Value, String> {
    conn.query_row(
        "SELECT id, scenario_id, ruleset, status, created_at, updated_at, current_location,
                objectives, procedure_state, runtime, play_source, scenario_revision, seed,
                deterministic, roller_state
         FROM campaigns WHERE id=?1",
        [campaign_id],
        |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "scenario_id": row.get::<_, String>(1)?,
                "ruleset": row.get::<_, String>(2)?,
                "status": row.get::<_, String>(3)?,
                "created_at": row.get::<_, String>(4)?,
                "updated_at": row.get::<_, String>(5)?,
                "current_location": row.get::<_, Option<String>>(6)?,
                "objectives": parse_json(row.get::<_, Option<String>>(7)?, "{}").unwrap_or_else(|_| json!({})),
                "procedure_state": parse_json(row.get::<_, Option<String>>(8)?, "{}").unwrap_or_else(|_| json!({})),
                "runtime": parse_json(row.get::<_, Option<String>>(9)?, "null").unwrap_or(Value::Null),
                "play_source": row.get::<_, Option<String>>(10)?.unwrap_or_else(|| "unknown".into()),
                "scenario_revision": row.get::<_, Option<String>>(11)?,
                "seed": row.get::<_, Option<i64>>(12)?,
                "deterministic": row.get::<_, Option<i64>>(13)?.unwrap_or(1) != 0,
                "roller_state": parse_json(row.get::<_, Option<String>>(14)?, "null").unwrap_or(Value::Null),
            }))
        },
    )
    .optional()
    .map_err(|err| err.to_string())?
    .ok_or_else(|| format!("No campaign {campaign_id:?} in {path}"))
}

fn load_snapshot(conn: &Connection, campaign_id: &str, path: &str) -> Result<Value, String> {
    let mut campaign = load_metadata(conn, campaign_id, path)?;
    let mut entities = Map::new();
    let mut stmt = conn
        .prepare("SELECT id, kind, name, data FROM entities WHERE campaign_id=?1 ORDER BY id")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([campaign_id], |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "kind": row.get::<_, String>(1)?,
                "name": row.get::<_, String>(2)?,
                "data": parse_json(row.get::<_, Option<String>>(3)?, "{}").unwrap_or_else(|_| json!({})),
            }))
        })
        .map_err(|err| err.to_string())?;
    for row in rows {
        let entity = row.map_err(|err| err.to_string())?;
        let id = entity
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        entities.insert(id, entity);
    }
    campaign["entities"] = Value::Object(entities);
    campaign["edges"] = json_rows(
        conn,
        "SELECT src, dst, relation, data FROM edges WHERE campaign_id=?1 ORDER BY src, dst, relation",
        campaign_id,
        |row| {
            Ok(json!({
                "src": row.get::<_, String>(0)?,
                "dst": row.get::<_, String>(1)?,
                "relation": row.get::<_, String>(2)?,
                "data": parse_json(row.get::<_, Option<String>>(3)?, "{}").unwrap_or_else(|_| json!({})),
            }))
        },
    )?;
    campaign["facts"] = json_rows(
        conn,
        "SELECT id, kind, text, known_by FROM facts WHERE campaign_id=?1 ORDER BY id",
        campaign_id,
        |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "kind": row.get::<_, String>(1)?,
                "text": row.get::<_, String>(2)?,
                "known_by": parse_json(row.get::<_, Option<String>>(3)?, "[]").unwrap_or_else(|_| json!([])),
            }))
        },
    )?;
    campaign["roll_log"] = json_rows(
        conn,
        "SELECT id, campaign_id, ts, actor, formula, total, dice, modifier, purpose, outcome
         FROM roll_log WHERE campaign_id=?1 ORDER BY rowid",
        campaign_id,
        |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "campaign_id": row.get::<_, String>(1)?,
                "ts": row.get::<_, String>(2)?,
                "actor": row.get::<_, String>(3)?,
                "formula": row.get::<_, String>(4)?,
                "total": row.get::<_, i64>(5)?,
                "dice": parse_json(row.get::<_, Option<String>>(6)?, "[]").unwrap_or_else(|_| json!([])),
                "modifier": row.get::<_, i64>(7)?,
                "purpose": row.get::<_, String>(8)?,
                "outcome": row.get::<_, Option<String>>(9)?,
            }))
        },
    )?;
    campaign["event_log"] = event_log(conn, campaign_id)?;
    campaign["utterances"] = match json_rows(
        conn,
        "SELECT id, role, who, text, ts FROM utterances WHERE campaign_id=?1 ORDER BY rowid",
        campaign_id,
        |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "role": row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                "who": row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                "text": row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                "ts": row.get::<_, Option<String>>(4)?.unwrap_or_default(),
            }))
        },
    ) {
        Ok(rows) => rows,
        Err(_) => json!([]),
    };
    Ok(campaign)
}

fn event_log(conn: &Connection, campaign_id: &str) -> Result<Value, String> {
    json_rows(
        conn,
        "SELECT id, campaign_id, ts, type, payload FROM event_log WHERE campaign_id=?1 ORDER BY rowid",
        campaign_id,
        |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "campaign_id": row.get::<_, String>(1)?,
                "ts": row.get::<_, String>(2)?,
                "type": row.get::<_, String>(3)?,
                "payload": parse_json(row.get::<_, Option<String>>(4)?, "{}").unwrap_or_else(|_| json!({})),
            }))
        },
    )
}

fn json_rows(
    conn: &Connection,
    sql: &str,
    campaign_id: &str,
    map: impl Fn(&rusqlite::Row<'_>) -> rusqlite::Result<Value>,
) -> Result<Value, String> {
    let mut stmt = conn.prepare(sql).map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([campaign_id], map)
        .map_err(|err| err.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|err| err.to_string())?);
    }
    Ok(Value::Array(out))
}

fn append_host_action(conn: &Connection, action: HostAction<'_>) -> Result<i64, String> {
    let campaign_id = action.campaign_id;
    let spec = action.spec;
    let ok = action.ok;
    let error = action.error;
    let chooser = action.chooser;
    let state = action.state;
    let receipt = action.receipt;
    if let Some(receipt) = receipt {
        if let Some(receipt_id) = receipt.get("id").and_then(Value::as_str) {
            if !receipt_id.is_empty() {
                let mut stmt = conn
                    .prepare("SELECT receipt FROM action_log WHERE campaign_id=?1")
                    .map_err(|err| err.to_string())?;
                let rows = stmt
                    .query_map([campaign_id], |row| row.get::<_, Option<String>>(0))
                    .map_err(|err| err.to_string())?;
                for row in rows {
                    if let Some(raw) = row.map_err(|err| err.to_string())? {
                        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) {
                            if map.get("id").and_then(Value::as_str) == Some(receipt_id) {
                                return Err("duplicate receipt".into());
                            }
                        }
                    }
                }
            }
        }
    }
    let seq: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM action_log WHERE campaign_id=?1",
            [campaign_id],
            |row| row.get(0),
        )
        .map_err(|err| err.to_string())?;
    let ts = iso_now(conn)?;
    conn.execute(
        "INSERT INTO action_log
         (campaign_id, seq, ts, spec, ok, error, chooser, state, receipt)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        rusqlite::params![
            campaign_id,
            seq,
            ts,
            json_text(spec)?,
            if ok { 1 } else { 0 },
            error,
            chooser,
            match state {
                Some(value) => Some(json_text(value)?),
                None => None,
            },
            match receipt {
                Some(value) => Some(json_text(value)?),
                None => None,
            },
        ],
    )
    .map_err(|err| err.to_string())?;
    Ok(seq)
}

fn pin_plan(conn: &Connection, published: &Value, scenario_digest: &str) -> Result<(), String> {
    let plan = published
        .get("plan")
        .ok_or_else(|| "published plan missing".to_string())?;
    let digest = published
        .get("digest")
        .and_then(Value::as_str)
        .ok_or_else(|| "published digest missing".to_string())?;
    let compiler = plan.get("compiler").and_then(Value::as_i64).unwrap_or(0);
    let catalogue = match plan.get("catalogue_digest") {
        Some(Value::String(text)) => text.clone(),
        Some(other) => json_text(other)?,
        None => String::new(),
    };
    conn.execute(
        "INSERT OR IGNORE INTO procedure_plans
         (digest, compiler, catalogue, document, source, operations, scenario_digest)
         VALUES (?1,?2,?3,?4,?5,?6,?7)",
        rusqlite::params![
            digest,
            compiler,
            catalogue,
            json_text(plan.get("document").unwrap_or(&Value::Null))?,
            json_text(plan.get("source").unwrap_or(&Value::Null))?,
            json_text(plan.get("operations").unwrap_or(&Value::Null))?,
            scenario_digest,
        ],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn remember_seated_on(conn: &Connection, identity: SeatedIdentity<'_>) -> Result<(), String> {
    let payload = json_text(identity.result)?;
    conn.execute(
        "INSERT INTO procedure_commands
         (campaign_id, command_id, kind, request_digest, result, receipt)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![
            identity.campaign_id,
            identity.command_id,
            identity.kind,
            identity.digest,
            payload,
            identity.command_id
        ],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn note_host_command(
    conn: &Connection,
    campaign_id: &str,
    command_row: &Value,
) -> Result<(), String> {
    conn.execute(
        "INSERT INTO procedure_commands
         (campaign_id, command_id, kind, request_digest, result, receipt)
         VALUES (?1,?2,?3,?4,?5,?6)",
        rusqlite::params![
            campaign_id,
            as_str(command_row, "command_id"),
            as_str(command_row, "kind"),
            as_str(command_row, "request"),
            json_text(command_row.get("stored").unwrap_or(&Value::Null))?,
            as_str(command_row, "receipt"),
        ],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn host_command(
    conn: &Connection,
    campaign_id: &str,
    command_id: &str,
) -> Result<Option<Value>, String> {
    conn.query_row(
        "SELECT request_digest, result, receipt FROM procedure_commands
         WHERE campaign_id=?1 AND command_id=?2",
        [campaign_id, command_id],
        |row| {
            Ok(json!({
                "request": row.get::<_, String>(0)?,
                "result": parse_json(Some(row.get::<_, String>(1)?), "null").unwrap_or(Value::Null),
                "receipt": row.get::<_, String>(2)?,
            }))
        },
    )
    .optional()
    .map_err(|err| err.to_string())
}

fn host_session(conn: &Connection, campaign_id: &str) -> Result<Option<Value>, String> {
    conn.query_row(
        "SELECT digest, sequence, phase, session, random_state, budgets, executor
         FROM procedure_sessions WHERE campaign_id=?1",
        [campaign_id],
        |row| {
            Ok(json!({
                "digest": row.get::<_, String>(0)?,
                "sequence": row.get::<_, i64>(1)?,
                "phase": row.get::<_, String>(2)?,
                "session": parse_json(Some(row.get::<_, String>(3)?), "{}").unwrap_or_else(|_| json!({})),
                "random_state": parse_json(Some(row.get::<_, String>(4)?), "{}").unwrap_or_else(|_| json!({})),
                "budgets": parse_json(Some(row.get::<_, String>(5)?), "{}").unwrap_or_else(|_| json!({})),
                "executor": row.get::<_, Option<String>>(6)?.unwrap_or_else(|| "python".into()),
            }))
        },
    )
    .optional()
    .map_err(|err| err.to_string())
}

fn host_commit_turn(
    conn: &Connection,
    campaign_id: &str,
    session_row: &Value,
    command_row: &Value,
    events: &[Value],
    pending: Option<&Value>,
    crash: bool,
) -> Result<(), String> {
    note_host_command(conn, campaign_id, command_row)?;
    let sequence = session_row
        .get("sequence")
        .and_then(Value::as_i64)
        .ok_or_else(|| "session sequence missing".to_string())?;
    conn.execute(
        "INSERT INTO procedure_sessions
         (campaign_id, digest, sequence, phase, session, random_state, budgets, executor)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8)
         ON CONFLICT(campaign_id) DO UPDATE SET
           sequence=excluded.sequence, phase=excluded.phase, session=excluded.session,
           random_state=excluded.random_state, budgets=excluded.budgets, executor=excluded.executor",
        rusqlite::params![
            campaign_id,
            as_str(session_row, "digest"),
            sequence,
            as_str(session_row, "phase"),
            json_text(session_row.get("session").unwrap_or(&Value::Null))?,
            json_text(session_row.get("random_state").unwrap_or(&Value::Null))?,
            json_text(session_row.get("budgets").unwrap_or(&Value::Null))?,
            session_row
                .get("executor")
                .and_then(Value::as_str)
                .unwrap_or("python"),
        ],
    )
    .map_err(|err| err.to_string())?;
    for (ordinal, event) in events.iter().enumerate() {
        let event_id = format!("{campaign_id}:{sequence}:{ordinal}");
        conn.execute(
            "INSERT INTO procedure_events (campaign_id, seq, ordinal, visibility, body)
             VALUES (?1,?2,?3,?4,?5)",
            rusqlite::params![
                campaign_id,
                sequence,
                ordinal as i64,
                event
                    .get("visibility")
                    .and_then(Value::as_str)
                    .unwrap_or("public"),
                json_text(event)?,
            ],
        )
        .map_err(|err| err.to_string())?;
        conn.execute(
            "INSERT INTO procedure_outbox (event_id, sink, state) VALUES (?1, 'table', 'pending')",
            [event_id],
        )
        .map_err(|err| err.to_string())?;
    }
    write_pending_conn(conn, campaign_id, pending)?;
    if crash {
        return Err("crash".into());
    }
    Ok(())
}

fn write_pending_conn(
    conn: &Connection,
    campaign_id: &str,
    pending: Option<&Value>,
) -> Result<(), String> {
    let Some(pending) = pending else {
        return Ok(());
    };
    if let Some(entity) = pending.get("entity").and_then(Value::as_array) {
        if entity.len() >= 2 {
            conn.execute(
                "UPDATE entities SET data=?1 WHERE campaign_id=?2 AND id=?3",
                rusqlite::params![
                    json_text(&entity[1])?,
                    campaign_id,
                    entity[0].as_str().unwrap_or(""),
                ],
            )
            .map_err(|err| err.to_string())?;
        }
    }
    if let Some(edge) = pending.get("edge").and_then(Value::as_array) {
        if edge.len() >= 3 {
            conn.execute(
                "INSERT INTO edges (campaign_id, src, dst, relation, data)
                 VALUES (?1,?2,?3,?4,'{}')",
                rusqlite::params![
                    campaign_id,
                    edge[0].as_str().unwrap_or(""),
                    edge[1].as_str().unwrap_or(""),
                    edge[2].as_str().unwrap_or(""),
                ],
            )
            .map_err(|err| err.to_string())?;
        }
    }
    Ok(())
}

fn commit_campaign_segment(
    conn: &Connection,
    campaign_id: &str,
    session_row: &Value,
    command_row: &Value,
    events: &[Value],
    crash: bool,
) -> Result<String, String> {
    let sequence = session_row
        .get("sequence")
        .and_then(Value::as_i64)
        .ok_or_else(|| "session sequence missing".to_string())?;
    let receipt = as_str(command_row, "receipt").to_string();
    conn.execute(
        "INSERT INTO procedure_commands (
            campaign_id, command_id, seat, kind, request_digest,
            base_version, outcome_version, input, result, receipt
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        rusqlite::params![
            campaign_id,
            as_str(command_row, "command_id"),
            command_row
                .get("seat")
                .and_then(Value::as_str)
                .unwrap_or(""),
            as_str(command_row, "kind"),
            as_str(command_row, "request"),
            command_row
                .get("base_version")
                .and_then(Value::as_i64)
                .unwrap_or(sequence),
            command_row
                .get("outcome_version")
                .and_then(Value::as_i64)
                .unwrap_or(sequence),
            json_text(command_row.get("input").unwrap_or(&json!({})))?,
            json_text(command_row.get("stored").unwrap_or(&Value::Null))?,
            receipt,
        ],
    )
    .map_err(|err| err.to_string())?;
    conn.execute(
        "INSERT INTO procedure_sessions (
            campaign_id, digest, sequence, phase, session, random_state,
            budgets, claims, effects, epochs, executor
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
         ON CONFLICT(campaign_id) DO UPDATE SET
            sequence=excluded.sequence, phase=excluded.phase, session=excluded.session,
            random_state=excluded.random_state, budgets=excluded.budgets,
            claims=excluded.claims, effects=excluded.effects, epochs=excluded.epochs,
            executor=excluded.executor",
        rusqlite::params![
            campaign_id,
            as_str(session_row, "digest"),
            sequence,
            as_str(session_row, "phase"),
            json_text(session_row.get("session").unwrap_or(&Value::Null))?,
            json_text(session_row.get("random_state").unwrap_or(&Value::Null))?,
            json_text(session_row.get("budgets").unwrap_or(&Value::Null))?,
            json_text(session_row.get("claims").unwrap_or(&json!({})))?,
            json_text(session_row.get("effects").unwrap_or(&json!([])))?,
            json_text(session_row.get("epochs").unwrap_or(&json!({})))?,
            session_row
                .get("executor")
                .and_then(Value::as_str)
                .unwrap_or("python"),
        ],
    )
    .map_err(|err| err.to_string())?;
    for (ordinal, event) in events.iter().enumerate() {
        let event_id = format!("{campaign_id}:{sequence}:{ordinal}");
        conn.execute(
            "INSERT INTO procedure_events (
                campaign_id, seq, ordinal, visibility, event_type, lineage,
                causation, source_path, before_delta, after_delta, tape, body
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            rusqlite::params![
                campaign_id,
                sequence,
                ordinal as i64,
                event
                    .get("visibility")
                    .and_then(Value::as_str)
                    .unwrap_or("public"),
                event.get("type").and_then(Value::as_str).unwrap_or(""),
                event.get("lineage").and_then(Value::as_str).unwrap_or(""),
                event
                    .get("causation")
                    .and_then(Value::as_str)
                    .unwrap_or(as_str(command_row, "command_id")),
                event.get("source").and_then(Value::as_str).unwrap_or(""),
                json_text(event.get("before").unwrap_or(&json!({})))?,
                json_text(event.get("after").unwrap_or(&json!({})))?,
                event.get("tape").and_then(Value::as_str).unwrap_or(""),
                json_text(event)?,
            ],
        )
        .map_err(|err| err.to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO procedure_outbox (event_id, sink, state, sequence, retry)
             VALUES (?1, 'table', 'pending', ?2, 0)",
            rusqlite::params![event_id, sequence],
        )
        .map_err(|err| err.to_string())?;
        conn.execute(
            "INSERT INTO event_log (id, campaign_id, ts, type, payload)
             VALUES (?1,?2,?3,'procedure',?4)",
            rusqlite::params![
                event_id,
                campaign_id,
                receipt,
                json_text(&json!({"receipt": receipt}))?,
            ],
        )
        .map_err(|err| err.to_string())?;
    }
    if crash {
        return Err("crash".into());
    }
    Ok(receipt)
}

pub fn execute_archive_sql(
    conn: &Connection,
    sql: &str,
    params: &[Value],
) -> Result<Value, String> {
    execute_sql(conn, sql, params)
}

fn sql_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub fn refuse_archive_script(sql: &str) -> Result<(), String> {
    let _ = sql;
    Err("Python SQL cannot write a live campaign".into())
}

fn refuse_sql_write(sql: &str) -> Result<(), String> {
    let trimmed = sql.trim().trim_end_matches(';').trim();
    if trimmed.contains(';') {
        return Err("Python SQL cannot write a live campaign".into());
    }
    let upper = trimmed.to_ascii_uppercase();
    if upper.starts_with("SELECT")
        || upper.starts_with("WITH")
        || upper.starts_with("EXPLAIN")
        || (upper.starts_with("PRAGMA") && !upper.contains('='))
    {
        return Ok(());
    }
    Err("Python SQL cannot write a live campaign".into())
}

fn execute_sql(conn: &Connection, sql: &str, params: &[Value]) -> Result<Value, String> {
    let trimmed = sql.trim();
    let upper = trimmed.to_ascii_uppercase();
    refuse_sql_write(trimmed)?;
    let bound: Vec<rusqlite::types::Value> = params.iter().map(json_to_sql).collect();
    let mut stmt = conn.prepare(sql).map_err(|err| err.to_string())?;
    if !stmt.readonly() {
        return Err("Python SQL cannot write a live campaign".into());
    }
    let columns: Vec<String> = stmt.column_names().map(str::to_string).collect();
    if stmt.readonly()
        || upper.starts_with("SELECT")
        || upper.starts_with("PRAGMA")
        || upper.starts_with("WITH")
    {
        let mut rows = stmt
            .query(params_from_iter(bound.iter()))
            .map_err(|err| err.to_string())?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(|err| err.to_string())? {
            let mut values = Vec::new();
            let mut object = Map::new();
            for (index, name) in columns.iter().enumerate() {
                let value = sql_to_json(row.get_ref(index).map_err(|err| err.to_string())?);
                object.insert(name.clone(), value.clone());
                values.push(value);
            }
            out.push(json!({"values": values, "map": object}));
        }
        return Ok(json!({"columns": columns, "rows": out, "rowcount": out.len()}));
    }
    Err("Python SQL cannot write a live campaign".into())
}

fn json_to_sql(value: &Value) -> rusqlite::types::Value {
    match value {
        Value::Null => rusqlite::types::Value::Null,
        Value::Bool(flag) => rusqlite::types::Value::Integer(if *flag { 1 } else { 0 }),
        Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                rusqlite::types::Value::Integer(int)
            } else {
                rusqlite::types::Value::Real(number.as_f64().unwrap_or(0.0))
            }
        }
        Value::String(text) => rusqlite::types::Value::Text(text.clone()),
        other => rusqlite::types::Value::Text(other.to_string()),
    }
}

/// Record that a native write transaction has started. Tests set
/// `ENEDI_WRITE_MARKER` to a marker path. `ENEDI_WRITE_HOLD` keeps that
/// transaction open until the writer is killed. Production never sets either.
fn note_native_write() {
    if let Ok(path) = std::env::var("ENEDI_WRITE_MARKER") {
        if !path.is_empty() {
            let _ = std::fs::write(&path, "in-write");
        }
    }
    if let Ok(hold) = std::env::var("ENEDI_WRITE_HOLD") {
        if !hold.is_empty() {
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }
    }
}

/// Hold an open write so a parent process can kill this one. Tests set
/// `ENEDI_CRASH_HOLD` to a marker path. Production never sets that variable.
fn hold_crash_if_asked(boundary: &str) {
    if let Ok(path) = std::env::var("ENEDI_CRASH_HOLD") {
        if !path.is_empty() {
            let _ = std::fs::write(&path, boundary);
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }
    }
}

/// Read a closed SQLite file without migrating it. Backup and restore use this
/// probe so the host does not open a second Python connection.
pub fn probe_sqlite_file(path: &str) -> Result<(String, i32), String> {
    if path.is_empty() || path == ":memory:" {
        return Err("Cannot probe an in-memory store".into());
    }
    let check = |flags| -> rusqlite::Result<(Connection, String)> {
        let conn = Connection::open_with_flags(path, flags)?;
        conn.busy_timeout(Duration::from_millis(250))?;
        let integrity = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        Ok((conn, integrity))
    };
    // A finished copy is in WAL mode with no -wal file beside it. The SQLite that
    // ships with macOS will not open such a file read-only. With no -wal file there
    // is nothing to fold in, so opening it for writing leaves its contents alone.
    let (conn, integrity) = match check(rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) {
        Err(err)
            if err.sqlite_error_code() == Some(rusqlite::ErrorCode::CannotOpen)
                && !std::path::Path::new(&format!("{path}-wal")).exists() =>
        {
            check(rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
        }
        read => read,
    }
    .map_err(|err| format!("Backup integrity check failed: {err}"))?;
    if integrity != "ok" {
        return Err(format!("Backup integrity check failed: {integrity}"));
    }
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|err| err.to_string())?;
    Ok((integrity, version))
}

fn sql_to_json(value: rusqlite::types::ValueRef<'_>) -> Value {
    match value {
        rusqlite::types::ValueRef::Null => Value::Null,
        rusqlite::types::ValueRef::Integer(int) => json!(int),
        rusqlite::types::ValueRef::Real(real) => json!(real),
        rusqlite::types::ValueRef::Text(text) => json!(String::from_utf8_lossy(text).into_owned()),
        rusqlite::types::ValueRef::Blob(bytes) => json!(bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Store, SCHEMA_VERSION};
    use serde_json::json;

    fn temp_db(name: &str) -> std::path::PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "enedi-host-store-{name}-{}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn a_new_file_opens_and_round_trips_a_live_snapshot() {
        let path = temp_db("snapshot");
        let mut store = Store::open(path.to_str().unwrap()).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        store
            .save_snapshot(&json!({
                "id": "played",
                "scenario_id": "square",
                "ruleset": "harbour",
                "status": "active",
                "created_at": "2026-12-21T00:00:00Z",
                "current_location": "square",
                "objectives": {},
                "entities": {
                    "pc": {"id": "pc", "kind": "pc", "name": "Ada", "data": {"hp": 9, "max_hp": 12}}
                },
                "edges": [],
                "facts": [{"id": "secret", "kind": "gm_secret", "text": "Private map", "known_by": ["pc"]}],
                "roll_log": [],
                "event_log": [],
                "utterances": [],
                "procedure_state": {"pending": {"decision": "d1"}},
                "roller_state": {"seed": 7, "version": 3, "state": [4], "gauss": null},
                "runtime": null,
                "play_source": "scripted",
                "deterministic": true
            }))
            .unwrap();
        store.save_transcript("played", "Ada searches.").unwrap();
        let loaded = store.load_snapshot("played").unwrap();
        assert_eq!(loaded["entities"]["pc"]["data"]["hp"], 9);
        assert_eq!(loaded["facts"][0]["known_by"][0], "pc");
        assert_eq!(loaded["roller_state"]["seed"], 7);
        assert_eq!(
            store.read_transcript("played").unwrap().as_deref(),
            Some("Ada searches.")
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_future_schema_is_refused_before_any_write() {
        let path = temp_db("future");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(&format!(
                "PRAGMA user_version={}; CREATE TABLE campaigns (id TEXT PRIMARY KEY);",
                SCHEMA_VERSION + 1
            ))
            .unwrap();
        }
        let err = Store::open(path.to_str().unwrap()).unwrap_err();
        assert!(err.contains("newer than supported"));
        let conn = Connection::open(&path).unwrap();
        let version: i32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION + 1);
        let _ = std::fs::remove_file(&path);
    }

    fn played_campaign(hp: i64) -> serde_json::Value {
        json!({
            "id": "played",
            "scenario_id": "square",
            "ruleset": "harbour",
            "status": "active",
            "created_at": "2026-12-21T00:00:00Z",
            "current_location": "square",
            "objectives": {},
            "entities": {
                "pc": {"id": "pc", "kind": "pc", "name": "Ada", "data": {"hp": hp, "max_hp": 12}}
            },
            "edges": [],
            "facts": [],
            "roll_log": [],
            "event_log": [],
            "utterances": [],
            "procedure_state": {},
            "roller_state": {"seed": 7, "version": 3, "state": [4], "gauss": null},
            "runtime": null,
            "play_source": "scripted",
            "deterministic": true
        })
    }

    #[test]
    fn a_crash_at_each_write_boundary_leaves_the_previous_campaign() {
        let path = temp_db("crash-boundary");
        let mut store = Store::open(path.to_str().unwrap()).unwrap();
        store.save_snapshot(&played_campaign(10)).unwrap();
        let spec = json!({"type": "heal", "target": "pc", "command_id": "heal-1"});
        let receipt = json!({"id": "heal-1", "ok": true});
        let result = json!({"ok": true, "status": "completed"});
        let identity = SeatedIdentity {
            campaign_id: "played",
            command_id: "heal-1",
            kind: "heal",
            digest: "digest-heal-1",
            result: &result,
        };
        let action = HostAction {
            campaign_id: "played",
            spec: &spec,
            ok: true,
            error: None,
            chooser: None,
            state: None,
            receipt: Some(&receipt),
        };

        let err = store
            .commit_host_outcome_with_identity(
                &played_campaign(9),
                action,
                Some(identity),
                Some("campaign"),
            )
            .unwrap_err();
        assert!(err.contains("crash after campaign write"));
        assert_eq!(
            store.load_snapshot("played").unwrap()["entities"]["pc"]["data"]["hp"],
            10
        );
        assert!(store.load_action_log("played").unwrap().is_empty());
        assert!(store.seated_command("played", "heal-1").unwrap().is_none());

        let identity = SeatedIdentity {
            campaign_id: "played",
            command_id: "heal-1",
            kind: "heal",
            digest: "digest-heal-1",
            result: &result,
        };
        let action = HostAction {
            campaign_id: "played",
            spec: &spec,
            ok: true,
            error: None,
            chooser: None,
            state: None,
            receipt: Some(&receipt),
        };
        let err = store
            .commit_host_outcome_with_identity(
                &played_campaign(9),
                action,
                Some(identity),
                Some("receipt"),
            )
            .unwrap_err();
        assert!(err.contains("crash after receipt write"));
        assert_eq!(
            store.load_snapshot("played").unwrap()["entities"]["pc"]["data"]["hp"],
            10
        );
        assert!(store.load_action_log("played").unwrap().is_empty());
        assert!(store.seated_command("played", "heal-1").unwrap().is_none());

        let identity = SeatedIdentity {
            campaign_id: "played",
            command_id: "heal-1",
            kind: "heal",
            digest: "digest-heal-1",
            result: &result,
        };
        let action = HostAction {
            campaign_id: "played",
            spec: &spec,
            ok: true,
            error: None,
            chooser: None,
            state: None,
            receipt: Some(&receipt),
        };
        let err = store
            .commit_host_outcome_with_identity(
                &played_campaign(9),
                action,
                Some(identity),
                Some("identity"),
            )
            .unwrap_err();
        assert!(err.contains("crash after identity write"));
        assert_eq!(
            store.load_snapshot("played").unwrap()["entities"]["pc"]["data"]["hp"],
            10
        );
        assert!(store.load_action_log("played").unwrap().is_empty());
        assert!(store.seated_command("played", "heal-1").unwrap().is_none());

        let identity = SeatedIdentity {
            campaign_id: "played",
            command_id: "heal-1",
            kind: "heal",
            digest: "digest-heal-1",
            result: &result,
        };
        let action = HostAction {
            campaign_id: "played",
            spec: &spec,
            ok: true,
            error: None,
            chooser: None,
            state: None,
            receipt: Some(&receipt),
        };
        store
            .commit_host_outcome_with_identity(&played_campaign(9), action, Some(identity), None)
            .unwrap();
        assert_eq!(
            store.load_snapshot("played").unwrap()["entities"]["pc"]["data"]["hp"],
            9
        );
        assert_eq!(store.load_action_log("played").unwrap().len(), 1);
        assert_eq!(
            store.seated_command("played", "heal-1").unwrap().unwrap()["digest"],
            "digest-heal-1"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_native_probe_reads_a_backup_without_migrating_it() {
        let path = temp_db("probe");
        {
            let mut store = Store::open(path.to_str().unwrap()).unwrap();
            store.save_snapshot(&played_campaign(10)).unwrap();
        }
        let (integrity, version) = probe_sqlite_file(path.to_str().unwrap()).unwrap();
        assert_eq!(integrity, "ok");
        assert_eq!(version, SCHEMA_VERSION);
        let corrupt = temp_db("probe-corrupt");
        std::fs::write(&corrupt, b"CORRUPT").unwrap();
        let err = probe_sqlite_file(corrupt.to_str().unwrap()).unwrap_err();
        assert!(err.contains("Backup integrity check failed"), "{err}");
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&corrupt);
    }

    #[test]
    fn a_crash_while_finishing_a_waiting_step_keeps_the_parked_row() {
        let path = temp_db("waiting-crash");
        let mut store = Store::open(path.to_str().unwrap()).unwrap();
        store.save_snapshot(&played_campaign(10)).unwrap();
        let waiting = json!({"id": "wait-1", "status": "waiting_roll"});
        let seq = store
            .append_host_action(HostAction {
                campaign_id: "played",
                spec: &json!({"type": "kernel_action", "action": "search", "command_id": "wait-1"}),
                ok: true,
                error: None,
                chooser: None,
                state: None,
                receipt: Some(&waiting),
            })
            .unwrap();
        let finished = json!({"type": "kernel_action", "action": "search", "command_id": "wait-1"});
        let receipt = json!({"id": "wait-1", "ok": true, "status": "completed"});
        let result = json!({"ok": true, "status": "completed"});
        let identity = SeatedIdentity {
            campaign_id: "played",
            command_id: "wait-1",
            kind: "kernel_action",
            digest: "digest-wait-1",
            result: &result,
        };
        let err = store
            .finish_waiting_step_with_crash(
                "played",
                seq,
                &finished,
                None,
                Some(&receipt),
                Some(identity),
                Some("waiting"),
            )
            .unwrap_err();
        assert!(err.contains("crash after waiting write"), "{err}");
        assert_eq!(
            store.load_action_log("played").unwrap()[0]["receipt"]["status"],
            "waiting_roll"
        );
        assert!(store.seated_command("played", "wait-1").unwrap().is_none());
        let identity = SeatedIdentity {
            campaign_id: "played",
            command_id: "wait-1",
            kind: "kernel_action",
            digest: "digest-wait-1",
            result: &result,
        };
        let err = store
            .finish_waiting_step_with_crash(
                "played",
                seq,
                &finished,
                None,
                Some(&receipt),
                Some(identity),
                Some("identity"),
            )
            .unwrap_err();
        assert!(err.contains("crash after identity write"), "{err}");
        assert_eq!(
            store.load_action_log("played").unwrap()[0]["receipt"]["status"],
            "waiting_roll"
        );
        assert!(store.seated_command("played", "wait-1").unwrap().is_none());
        let identity = SeatedIdentity {
            campaign_id: "played",
            command_id: "wait-1",
            kind: "kernel_action",
            digest: "digest-wait-1",
            result: &result,
        };
        store
            .finish_waiting_step(
                "played",
                seq,
                &finished,
                None,
                Some(&receipt),
                Some(identity),
            )
            .unwrap();
        assert_eq!(
            store.load_action_log("played").unwrap()[0]["receipt"]["status"],
            "completed"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_crash_while_saving_session_host_keeps_the_previous_presence() {
        let path = temp_db("session-crash");
        let mut store = Store::open(path.to_str().unwrap()).unwrap();
        store.save_snapshot(&played_campaign(10)).unwrap();
        store
            .save_session_host("played", r#"{"connections":{"ada":"played"}}"#)
            .unwrap();
        let err = store
            .save_session_host_with_crash(
                "played",
                r#"{"connections":{"ada":"played","bo":"played"}}"#,
                Some("session"),
            )
            .unwrap_err();
        assert!(err.contains("crash after session write"), "{err}");
        assert_eq!(
            store.load_session_host("played").unwrap().as_deref(),
            Some(r#"{"connections":{"ada":"played"}}"#)
        );
        let _ = std::fs::remove_file(&path);
    }
}
