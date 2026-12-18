//! Open the campaign SQLite file the Python host already writes.
//!
//! Rust can read schema 3 and commit one campaign outcome with its receipt and
//! replay entry. The host switch, Archive, and migrations stay on Python until
//! those recovery paths move.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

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

    /// Persist the campaign with the receipt and replay entry of that step.
    ///
    /// The three writes share one immediate transaction. A crash before the log
    /// row leaves the previous campaign. A receipt `id` already on this
    /// campaign's log is refused so a retry cannot store the same outcome twice.
    pub fn commit_outcome(
        &mut self,
        campaign: &CampaignRecord,
        entities: &[EntityRecord],
        spec: &Value,
        receipt: &Value,
    ) -> Result<i64, String> {
        self.commit_outcome_inner(campaign, entities, spec, receipt, false)
    }

    fn commit_outcome_inner(
        &mut self,
        campaign: &CampaignRecord,
        entities: &[EntityRecord],
        spec: &Value,
        receipt: &Value,
        crash_before_log: bool,
    ) -> Result<i64, String> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|err| err.to_string())?;
        save_campaign(&tx, campaign).map_err(|err| err.to_string())?;
        for entity in entities {
            upsert_entity(&tx, &campaign.id, entity).map_err(|err| err.to_string())?;
        }
        if crash_before_log {
            return Err("crash between writes".into());
        }
        let seq = append_action(&tx, &campaign.id, spec, receipt).map_err(|err| err.to_string())?;
        tx.commit().map_err(|err| err.to_string())?;
        Ok(seq)
    }

    #[cfg(test)]
    fn commit_outcome_crash_before_log(
        &mut self,
        campaign: &CampaignRecord,
        entities: &[EntityRecord],
        spec: &Value,
        receipt: &Value,
    ) -> Result<i64, String> {
        self.commit_outcome_inner(campaign, entities, spec, receipt, true)
    }
}

fn save_campaign(tx: &rusqlite::Transaction<'_>, campaign: &CampaignRecord) -> Result<(), String> {
    let procedure =
        serde_json::to_string(&campaign.procedure_state).map_err(|err| err.to_string())?;
    let roller = match &campaign.roller_state {
        Some(value) => Some(serde_json::to_string(value).map_err(|err| err.to_string())?),
        None => None,
    };
    let runtime = match &campaign.runtime {
        Some(value) => Some(serde_json::to_string(value).map_err(|err| err.to_string())?),
        None => None,
    };
    let updated = stamp();
    let changed = tx
        .execute(
            "UPDATE campaigns
             SET status = ?1,
                 updated_at = ?2,
                 current_location = ?3,
                 procedure_state = ?4,
                 roller_state = ?5,
                 runtime = ?6
             WHERE id = ?7",
            rusqlite::params![
                campaign.status,
                updated,
                campaign.current_location,
                procedure,
                roller,
                runtime,
                campaign.id,
            ],
        )
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err(format!("No campaign {:?} to update", campaign.id));
    }
    Ok(())
}

fn upsert_entity(
    tx: &rusqlite::Transaction<'_>,
    campaign_id: &str,
    entity: &EntityRecord,
) -> Result<(), String> {
    let data = serde_json::to_string(&entity.data).map_err(|err| err.to_string())?;
    tx.execute(
        "INSERT INTO entities (id, campaign_id, kind, name, data)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(id, campaign_id) DO UPDATE SET
           kind = excluded.kind,
           name = excluded.name,
           data = excluded.data",
        rusqlite::params![entity.id, campaign_id, entity.kind, entity.name, data],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn append_action(
    tx: &rusqlite::Transaction<'_>,
    campaign_id: &str,
    spec: &Value,
    receipt: &Value,
) -> Result<i64, String> {
    if let Some(receipt_id) = receipt.get("id").and_then(Value::as_str) {
        if !receipt_id.is_empty() {
            let mut stmt = tx
                .prepare("SELECT receipt FROM action_log WHERE campaign_id = ?")
                .map_err(|err| err.to_string())?;
            let rows = stmt
                .query_map([campaign_id], |row| {
                    let raw: Option<String> = row.get(0)?;
                    parse_optional(raw)
                })
                .map_err(|err| err.to_string())?;
            for row in rows {
                let prior = row.map_err(|err| err.to_string())?;
                if let Some(Value::Object(map)) = prior {
                    if map.get("id").and_then(Value::as_str) == Some(receipt_id) {
                        return Err("duplicate receipt".into());
                    }
                }
            }
        }
    }
    let next: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM action_log WHERE campaign_id = ?",
            [campaign_id],
            |row| row.get(0),
        )
        .map_err(|err| err.to_string())?;
    let spec_text = serde_json::to_string(spec).map_err(|err| err.to_string())?;
    let receipt_text = serde_json::to_string(receipt).map_err(|err| err.to_string())?;
    tx.execute(
        "INSERT INTO action_log
         (campaign_id, seq, ts, spec, ok, error, chooser, state, receipt)
         VALUES (?1, ?2, ?3, ?4, 1, NULL, NULL, NULL, ?5)",
        rusqlite::params![campaign_id, next, stamp(), spec_text, receipt_text],
    )
    .map_err(|err| err.to_string())?;
    Ok(next)
}

fn stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format!("{secs}")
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

    fn write_open_table(path: &std::path::Path) {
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
            INSERT INTO campaigns
                (id, scenario_id, ruleset, status, created_at, updated_at, current_location,
                 procedure_state, roller_state)
            VALUES
                ('played', 'square', 'ember-lite', 'active', '2026', '2026', 'square', '{}', NULL),
                ('other', 'square', 'ember-lite', 'active', '2026', '2026', 'square', '{}', NULL);
            INSERT INTO entities (id, campaign_id, kind, name, data)
            VALUES ('pc', 'played', 'pc', 'Vessa', '{"hp":10,"max_hp":12}');
            "#,
        )
        .unwrap();
    }

    #[test]
    fn a_rust_retry_commits_once_and_a_duplicate_receipt_is_refused() {
        let path = temp_db("commit-once");
        write_open_table(&path);
        let mut store = Store::open(path.to_str().unwrap()).unwrap();
        let before = store.load_campaign("played").unwrap();
        let other_before = store.load_campaign("other").unwrap();
        let entities_before = store.load_entities("played").unwrap();
        assert!(store.load_action_receipts("played").unwrap().is_empty());

        let mut campaign = before.clone();
        campaign.procedure_state = json!({"pending": {"decision": "decision-1", "name": "search"}});
        campaign.roller_state = Some(json!({"seed": 3, "version": 3, "state": [1], "gauss": null}));
        let entities = vec![EntityRecord {
            id: "pc".into(),
            kind: "pc".into(),
            name: "Vessa".into(),
            data: json!({"hp": 9, "max_hp": 12}),
        }];
        let spec = json!({"type": "kernel_action", "action": "search"});
        let receipt = json!({
            "id": "rcpt-search",
            "ok": true,
            "outcome": {"id": "waiting"},
            "decision": "decision-1"
        });

        let err = store
            .commit_outcome_crash_before_log(&campaign, &entities, &spec, &receipt)
            .unwrap_err();
        assert!(err.contains("crash between writes"), "{err}");
        assert_eq!(store.load_campaign("played").unwrap(), before);
        assert_eq!(store.load_entities("played").unwrap(), entities_before);
        assert!(store.load_action_receipts("played").unwrap().is_empty());
        assert_eq!(store.load_campaign("other").unwrap(), other_before);

        let seq = store
            .commit_outcome(&campaign, &entities, &spec, &receipt)
            .unwrap();
        assert_eq!(seq, 1);
        let kept = store.load_campaign("played").unwrap();
        assert_eq!(
            kept.procedure_state["pending"]["decision"],
            json!("decision-1")
        );
        assert_eq!(kept.roller_state.as_ref().unwrap()["seed"], json!(3));
        assert_eq!(
            store.load_entities("played").unwrap()[0].data["hp"],
            json!(9)
        );
        let receipts = store.load_action_receipts("played").unwrap();
        assert_eq!(receipts.len(), 1);
        assert_eq!(receipts[0].as_ref().unwrap()["id"], json!("rcpt-search"));
        assert_eq!(store.load_campaign("other").unwrap(), other_before);

        let mut again = kept.clone();
        again.procedure_state = json!({});
        again.roller_state = Some(json!({"seed": 99, "version": 3, "state": [2], "gauss": null}));
        let again_entities = vec![EntityRecord {
            id: "pc".into(),
            kind: "pc".into(),
            name: "Vessa".into(),
            data: json!({"hp": 1, "max_hp": 12}),
        }];
        let dup = store
            .commit_outcome(
                &again,
                &again_entities,
                &json!({"type": "kernel_action", "action": "answer"}),
                &json!({
                    "id": "rcpt-search",
                    "ok": true,
                    "outcome": {"id": "waiting"},
                    "decision": "decision-1"
                }),
            )
            .unwrap_err();
        assert!(dup.contains("duplicate receipt"), "{dup}");
        assert_eq!(store.load_campaign("played").unwrap(), kept);
        assert_eq!(
            store.load_entities("played").unwrap()[0].data["hp"],
            json!(9)
        );
        assert_eq!(store.load_action_receipts("played").unwrap().len(), 1);
        assert_eq!(store.load_campaign("other").unwrap(), other_before);
        let _ = std::fs::remove_file(&path);
    }
}
