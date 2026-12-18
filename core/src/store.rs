//! Read the campaign SQLite file the Python host already writes.
//!
//! The first M3 slice keeps that database readable from Rust. Writes, the
//! host switch, and Archive stay on Python until the recovery tests move.

use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

/// Matches `engine/dmcore/state.py` `SCHEMA_VERSION`.
pub const SCHEMA_VERSION: i32 = 3;

/// An open campaign database. One connection; callers serialise writers.
pub struct Store {
    conn: Connection,
    path: String,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").field("path", &self.path).finish()
    }
}

/// Campaign row fields needed to resume play without hydrating the full graph.
#[derive(Debug, Clone, PartialEq)]
pub struct CampaignRecord {
    pub id: String,
    pub scenario_id: String,
    pub ruleset: String,
    pub status: String,
    pub current_location: Option<String>,
    pub procedure_state: Value,
    pub roller_state: Option<Value>,
    pub runtime: Option<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntityRecord {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub data: Value,
}

impl Store {
    /// Open an existing campaign file. A schema newer than this build is refused
    /// and the file is left alone. Older schemas are not migrated here yet.
    pub fn open(path: &str) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|err| err.to_string())?;
        let store = Self {
            conn,
            path: path.to_string(),
        };
        store.check_schema()?;
        Ok(store)
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn schema_version(&self) -> Result<i32, String> {
        self.conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(|err| err.to_string())
    }

    fn check_schema(&self) -> Result<(), String> {
        let ver = self.schema_version()?;
        if ver > SCHEMA_VERSION {
            return Err(format!(
                "Campaign DB schema version {ver} is newer than supported {SCHEMA_VERSION} ({})",
                self.path
            ));
        }
        if ver < SCHEMA_VERSION && ver != 0 {
            return Err(format!(
                "Campaign DB schema version {ver} needs migration to {SCHEMA_VERSION} ({})",
                self.path
            ));
        }
        Ok(())
    }

    pub fn load_campaign(&self, campaign_id: &str) -> Result<CampaignRecord, String> {
        self.conn
            .query_row(
                "SELECT id, scenario_id, ruleset, status, current_location,
                        procedure_state, roller_state, runtime
                 FROM campaigns WHERE id = ?",
                [campaign_id],
                |row| {
                    let procedure_raw: Option<String> = row.get(5)?;
                    let roller_raw: Option<String> = row.get(6)?;
                    let runtime_raw: Option<String> = row.get(7)?;
                    Ok(CampaignRecord {
                        id: row.get(0)?,
                        scenario_id: row.get(1)?,
                        ruleset: row.get(2)?,
                        status: row.get(3)?,
                        current_location: row.get(4)?,
                        procedure_state: parse_object(procedure_raw, "{}")?,
                        roller_state: parse_optional(roller_raw)?,
                        runtime: parse_optional(runtime_raw)?,
                    })
                },
            )
            .optional()
            .map_err(|err| err.to_string())?
            .ok_or_else(|| format!("No campaign {campaign_id:?} in {}", self.path))
    }

    pub fn load_entities(&self, campaign_id: &str) -> Result<Vec<EntityRecord>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, kind, name, data FROM entities
                 WHERE campaign_id = ? ORDER BY id",
            )
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map([campaign_id], |row| {
                let data_raw: Option<String> = row.get(3)?;
                Ok(EntityRecord {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    name: row.get(2)?,
                    data: parse_object(data_raw, "{}")?,
                })
            })
            .map_err(|err| err.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| err.to_string())?);
        }
        Ok(out)
    }

    pub fn load_action_receipts(&self, campaign_id: &str) -> Result<Vec<Option<Value>>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT receipt FROM action_log
                 WHERE campaign_id = ? ORDER BY seq",
            )
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map([campaign_id], |row| {
                let raw: Option<String> = row.get(0)?;
                parse_optional(raw)
            })
            .map_err(|err| err.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| err.to_string())?);
        }
        Ok(out)
    }
}

fn parse_object(raw: Option<String>, empty: &str) -> Result<Value, rusqlite::Error> {
    let text = raw.unwrap_or_else(|| empty.to_string());
    serde_json::from_str(&text).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
    })
}

fn parse_optional(raw: Option<String>) -> Result<Option<Value>, rusqlite::Error> {
    match raw {
        None => Ok(None),
        Some(text) if text.is_empty() => Ok(None),
        Some(text) => serde_json::from_str(&text).map(Some).map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use serde_json::json;
    use std::path::PathBuf;

    fn temp_db(name: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!("enedi-store-{name}-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    fn write_readable_campaign(path: &std::path::Path) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            r#"
            PRAGMA user_version=3;
            CREATE TABLE campaigns (
                id TEXT PRIMARY KEY,
                scenario_id TEXT NOT NULL,
                ruleset TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'active',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                current_location TEXT,
                objectives TEXT NOT NULL DEFAULT '{}',
                procedure_state TEXT,
                roller_state TEXT,
                runtime TEXT
            );
            CREATE TABLE entities (
                id TEXT NOT NULL,
                campaign_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                name TEXT NOT NULL,
                data TEXT NOT NULL,
                PRIMARY KEY (id, campaign_id)
            );
            CREATE TABLE action_log (
                campaign_id TEXT NOT NULL,
                seq INTEGER NOT NULL,
                ts TEXT NOT NULL,
                spec TEXT NOT NULL,
                ok INTEGER NOT NULL DEFAULT 1,
                error TEXT,
                chooser TEXT,
                state TEXT,
                receipt TEXT,
                PRIMARY KEY (campaign_id, seq)
            );
            "#,
        )
        .unwrap();
        conn.execute(
            "INSERT INTO campaigns
             (id, scenario_id, ruleset, status, created_at, updated_at, current_location,
              procedure_state, roller_state, runtime)
             VALUES (?1, ?2, ?3, 'active', '2026', '2026', 'square', ?4, ?5, NULL)",
            rusqlite::params![
                "played",
                "square",
                "ember-lite",
                json!({"pending": {"decision": "decision-1"}}).to_string(),
                json!({"seed": 3, "version": 3, "state": [1], "gauss": null}).to_string(),
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO entities (id, campaign_id, kind, name, data)
             VALUES ('pc', 'played', 'pc', 'Vessa', ?1)",
            [json!({"hp": 9, "max_hp": 12}).to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO action_log
             (campaign_id, seq, ts, spec, ok, receipt)
             VALUES ('played', 1, '2026', '{}', 1, ?1)",
            [json!({"id": "rcpt-search", "ok": true}).to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO campaigns
             (id, scenario_id, ruleset, status, created_at, updated_at, current_location)
             VALUES ('other', 'square', 'ember-lite', 'active', '2026', '2026', 'square')",
            [],
        )
        .unwrap();
    }

    #[test]
    fn rust_reads_the_campaign_file_python_already_writes() {
        let path = temp_db("readable");
        write_readable_campaign(&path);
        let store = Store::open(path.to_str().unwrap()).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);

        let played = store.load_campaign("played").unwrap();
        assert_eq!(played.ruleset, "ember-lite");
        assert_eq!(played.current_location.as_deref(), Some("square"));
        assert_eq!(
            played.procedure_state["pending"]["decision"],
            json!("decision-1")
        );
        assert_eq!(played.roller_state.as_ref().unwrap()["seed"], json!(3));
        assert!(played.runtime.is_none());

        let entities = store.load_entities("played").unwrap();
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0].name, "Vessa");
        assert_eq!(entities[0].data["hp"], json!(9));

        let receipts = store.load_action_receipts("played").unwrap();
        assert_eq!(receipts.len(), 1);
        assert_eq!(receipts[0].as_ref().unwrap()["id"], json!("rcpt-search"));

        let other = store.load_campaign("other").unwrap();
        assert_eq!(other.procedure_state, json!({}));
        assert!(other.roller_state.is_none());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn an_unknown_schema_is_refused_and_leaves_the_file_alone() {
        let path = temp_db("future");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(&format!(
            "PRAGMA user_version={};
             CREATE TABLE campaigns (
                 id TEXT PRIMARY KEY,
                 scenario_id TEXT NOT NULL,
                 ruleset TEXT NOT NULL,
                 status TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL,
                 current_location TEXT
             );
             INSERT INTO campaigns
                 (id, scenario_id, ruleset, status, created_at, updated_at, current_location)
             VALUES ('future', 'square', 'ember-lite', 'active', '2026', '2026', 'square');",
            SCHEMA_VERSION + 1
        ))
        .unwrap();
        drop(conn);

        let err = Store::open(path.to_str().unwrap()).unwrap_err();
        assert!(err.contains("newer than supported"), "{err}");
        assert!(err.contains(&(SCHEMA_VERSION + 1).to_string()), "{err}");

        let probe = Connection::open(&path).unwrap();
        let ver: i32 = probe
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(ver, SCHEMA_VERSION + 1);
        let id: String = probe
            .query_row("SELECT id FROM campaigns", [], |row| row.get(0))
            .unwrap();
        assert_eq!(id, "future");
        let _ = std::fs::remove_file(&path);
    }
}
