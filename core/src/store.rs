//! Open the campaign SQLite file the Python host already writes.
//!
//! Rust owns schema 3 open/migrate, campaign outcomes, content versions, action
//! and event logs, and seated command identities. An optional
//! [`crate::mirror::GraphMirror`] dual-writes after commit; a missing or failing
//! mirror never changes the SQLite result. Live host callers open this store
//! for writes; Archive lives in [`crate::archive`].

use crate::mirror::{mirror_after_commit, GraphMirror};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

/// Matches `engine/dmcore/state.py` `SCHEMA_VERSION`.
pub const SCHEMA_VERSION: i32 = 3;

/// An open campaign database. One connection; callers serialise writers.
pub struct Store {
    pub(crate) conn: Connection,
    pub(crate) path: String,
    pub(crate) mirror: Option<Box<dyn GraphMirror>>,
    pub(crate) tx_hold: u32,
    pub(crate) writer: Option<std::thread::ThreadId>,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("path", &self.path)
            .field("mirror", &self.mirror.is_some())
            .finish()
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

pub(crate) fn supported_schema(conn: &Connection, path: &str) -> Result<i32, String> {
    let ver: i32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|err| err.to_string())?;
    if ver > SCHEMA_VERSION {
        return Err(format!(
            "Campaign DB schema version {ver} is newer than supported {SCHEMA_VERSION} ({path})"
        ));
    }
    Ok(ver)
}

impl Store {
    /// Open an existing campaign file. A schema newer than this build is refused
    /// and the file is left alone. Older schemas migrate up to [`SCHEMA_VERSION`].
    /// A new file receives the current schema. Live host callers keep this
    /// connection open; they do not open a second SQLite handle on the same path.
    pub fn open(path: &str) -> Result<Self, String> {
        let conn = if path == ":memory:" {
            Connection::open_in_memory().map_err(|err| err.to_string())?
        } else {
            Connection::open(path).map_err(|err| err.to_string())?
        };
        let mut store = Self {
            conn,
            path: path.to_string(),
            mirror: None,
            tx_hold: 0,
            writer: None,
        };
        supported_schema(&store.conn, path)?;
        store.configure()?;
        store.migrate_if_needed()?;
        Ok(store)
    }

    fn configure(&self) -> Result<(), String> {
        if self.path != ":memory:" {
            self.conn
                .pragma_update(None, "journal_mode", "WAL")
                .map_err(|err| err.to_string())?;
        }
        self.conn
            .pragma_update(None, "foreign_keys", "ON")
            .map_err(|err| err.to_string())?;
        Ok(())
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// Attach or clear the optional graph mirror. SQLite remains authoritative.
    pub fn set_mirror(&mut self, mirror: Option<Box<dyn GraphMirror>>) {
        self.mirror = mirror;
    }

    pub fn schema_version(&self) -> Result<i32, String> {
        self.conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(|err| err.to_string())
    }

    fn migrate_if_needed(&mut self) -> Result<(), String> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|err| err.to_string())?;
        let ver = supported_schema(&tx, &self.path)?;
        crate::host_store::create_base_schema(&tx)?;
        if ver == 0 {
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)
                .map_err(|err| err.to_string())?;
        } else if ver < SCHEMA_VERSION {
            if ver < 2 {
                migrate_to_v2(&tx)?;
            }
            if ver < 3 {
                migrate_to_v3(&tx)?;
            }
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)
                .map_err(|err| err.to_string())?;
        }
        crate::host_store::ensure_base_columns(&tx)?;
        ensure_stats_tables(&tx)?;
        ensure_action_receipt_column(&tx)?;
        ensure_procedure_tables(&tx)?;
        crate::host_store::ensure_host_procedure_columns(&tx)?;
        normalize_unix_timestamps(&tx)?;
        tx.commit().map_err(|err| err.to_string())?;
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
        let seq = self.commit_outcome_inner(campaign, entities, spec, receipt, false)?;
        mirror_after_commit(&mut self.mirror, campaign, entities);
        Ok(seq)
    }

    fn commit_outcome_inner(
        &mut self,
        campaign: &CampaignRecord,
        entities: &[EntityRecord],
        spec: &Value,
        receipt: &Value,
        crash_before_log: bool,
    ) -> Result<i64, String> {
        self.with_write(|conn| {
            save_campaign(conn, campaign)?;
            for entity in entities {
                upsert_entity(conn, &campaign.id, entity)?;
            }
            if crash_before_log {
                return Err("crash between writes".into());
            }
            append_action(conn, &campaign.id, spec, receipt)
        })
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

    /// Path-independent digest of a scenario document for `scenario_versions`.
    ///
    /// Matches Python `json.dumps(..., sort_keys=True, default=str, separators=(",", ":"))`,
    /// including `ensure_ascii` escapes, so a historical revision still names the same document.
    pub fn content_revision(document: &Value) -> Result<String, String> {
        let text = canonical_json(document);
        let digest = Sha256::digest(text.as_bytes());
        Ok(hex_lower(&digest))
    }

    pub fn upsert_scenario_version(
        &mut self,
        scenario_id: &str,
        document: &Value,
        source: &str,
        revision: Option<&str>,
    ) -> Result<String, String> {
        let rev = match revision {
            Some(value) if !value.is_empty() => value.to_string(),
            _ => Self::content_revision(document)?,
        };
        let payload = python_stored_json(document);
        self.with_write(|conn| {
            conn.execute(
                "INSERT INTO scenario_versions (revision, scenario_id, captured_at, source, document)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(revision) DO UPDATE SET
                   scenario_id = excluded.scenario_id,
                   source = CASE
                     WHEN scenario_versions.source = 'save' THEN 'save'
                     ELSE excluded.source
                   END",
                rusqlite::params![rev, scenario_id, stamp(), source, payload],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })?;
        Ok(rev)
    }

    /// Record the scenario and ruleset package versions this campaign uses.
    /// A later library update does not change this pin.
    pub fn pin_campaign_packages(
        &mut self,
        pin: &crate::packages::CampaignPin,
    ) -> Result<(), String> {
        let payload = serde_json::to_string(pin).map_err(|err| err.to_string())?;
        self.with_write(|conn| {
            conn.execute(
                "INSERT INTO campaign_package_pins (campaign_id, pin, previous)
                 VALUES (?1, ?2, NULL)
                 ON CONFLICT(campaign_id) DO UPDATE SET pin = excluded.pin",
                rusqlite::params![pin.campaign_id, payload],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn load_campaign_package_pin(
        &self,
        campaign_id: &str,
    ) -> Result<Option<crate::packages::CampaignPin>, String> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT pin FROM campaign_package_pins WHERE campaign_id = ?",
                [campaign_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| err.to_string())?;
        match raw {
            Some(text) => serde_json::from_str(&text)
                .map(Some)
                .map_err(|err| err.to_string()),
            None => Ok(None),
        }
    }

    fn load_previous_campaign_package_pin(
        &self,
        campaign_id: &str,
    ) -> Result<Option<crate::packages::CampaignPin>, String> {
        let raw: Option<Option<String>> = self
            .conn
            .query_row(
                "SELECT previous FROM campaign_package_pins WHERE campaign_id = ?",
                [campaign_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| err.to_string())?;
        match raw.flatten() {
            Some(text) if !text.is_empty() => serde_json::from_str(&text)
                .map(Some)
                .map_err(|err| err.to_string()),
            _ => Ok(None),
        }
    }

    /// Intentional upgrade. A refused decision leaves the stored pin unchanged.
    pub fn upgrade_campaign_packages(
        &mut self,
        campaign_id: &str,
        scenario: &crate::packages::InstalledPackage,
        ruleset: &crate::packages::InstalledPackage,
        available: &[crate::packages::Available],
        scenario_manifest: &crate::packages::Manifest,
        intentional: bool,
    ) -> Result<crate::packages::CampaignPin, String> {
        let current = self
            .load_campaign_package_pin(campaign_id)?
            .ok_or_else(|| "This campaign has no package pin to upgrade.".to_string())?;
        let next = crate::packages::decide_campaign_upgrade(
            &current,
            scenario,
            ruleset,
            available,
            scenario_manifest,
            intentional,
        )?;
        let pin_json = serde_json::to_string(&next).map_err(|err| err.to_string())?;
        let previous_json = serde_json::to_string(&current).map_err(|err| err.to_string())?;
        self.with_write(|conn| {
            conn.execute(
                "UPDATE campaign_package_pins SET pin = ?1, previous = ?2 WHERE campaign_id = ?3",
                rusqlite::params![pin_json, previous_json, campaign_id],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })?;
        Ok(next)
    }

    /// Restore the previous campaign pin. A missing previous pin leaves the
    /// current pin unchanged.
    pub fn rollback_campaign_packages(
        &mut self,
        campaign_id: &str,
    ) -> Result<crate::packages::CampaignPin, String> {
        let current = self
            .load_campaign_package_pin(campaign_id)?
            .ok_or_else(|| "This campaign has no package pin to restore.".to_string())?;
        let previous = self.load_previous_campaign_package_pin(campaign_id)?;
        let restored = crate::packages::decide_campaign_rollback(&current, previous.as_ref())?;
        let pin_json = serde_json::to_string(&restored).map_err(|err| err.to_string())?;
        self.with_write(|conn| {
            conn.execute(
                "UPDATE campaign_package_pins SET pin = ?1, previous = NULL WHERE campaign_id = ?2",
                rusqlite::params![pin_json, campaign_id],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })?;
        Ok(restored)
    }

    pub fn load_scenario_version(&self, revision: &str) -> Result<Option<Value>, String> {
        self.conn
            .query_row(
                "SELECT revision, scenario_id, captured_at, source, document
                 FROM scenario_versions WHERE revision = ?",
                [revision],
                |row| {
                    let document_raw: String = row.get(4)?;
                    let document: Value = serde_json::from_str(&document_raw).map_err(|err| {
                        rusqlite::Error::FromSqlConversionFailure(
                            4,
                            rusqlite::types::Type::Text,
                            Box::new(err),
                        )
                    })?;
                    Ok(serde_json::json!({
                        "revision": row.get::<_, String>(0)?,
                        "scenario_id": row.get::<_, String>(1)?,
                        "captured_at": row.get::<_, String>(2)?,
                        "source": row.get::<_, String>(3)?,
                        "document": document,
                    }))
                },
            )
            .optional()
            .map_err(|err| err.to_string())
    }

    pub fn load_action_log(&self, campaign_id: &str) -> Result<Vec<Value>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT seq, ts, spec, ok, error, chooser, state, receipt FROM action_log
                 WHERE campaign_id = ? ORDER BY seq",
            )
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map([campaign_id], |row| {
                let spec_raw: String = row.get(2)?;
                let state_raw: Option<String> = row.get(6)?;
                let receipt_raw: Option<String> = row.get(7)?;
                Ok(serde_json::json!({
                    "seq": row.get::<_, i64>(0)?,
                    "ts": row.get::<_, String>(1)?,
                    "spec": parse_object(Some(spec_raw), "{}")?,
                    "ok": row.get::<_, i64>(3)? != 0,
                    "error": row.get::<_, Option<String>>(4)?,
                    "chooser": row.get::<_, Option<String>>(5)?,
                    "state": parse_optional(state_raw)?,
                    "receipt": parse_optional(receipt_raw)?,
                }))
            })
            .map_err(|err| err.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| err.to_string())?);
        }
        Ok(out)
    }

    pub fn event_rows(&self, campaign_id: &str) -> Result<Vec<Value>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, ts, type, payload FROM event_log
                 WHERE campaign_id = ? ORDER BY rowid",
            )
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map([campaign_id], |row| {
                let payload_raw: Option<String> = row.get(3)?;
                Ok(serde_json::json!({
                    "id": row.get::<_, String>(0)?,
                    "ts": row.get::<_, String>(1)?,
                    "type": row.get::<_, String>(2)?,
                    "payload": parse_object(payload_raw, "{}")?,
                }))
            })
            .map_err(|err| err.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| err.to_string())?);
        }
        Ok(out)
    }

    pub fn seated_command(
        &self,
        campaign_id: &str,
        command_id: &str,
    ) -> Result<Option<Value>, String> {
        self.conn
            .query_row(
                "SELECT request_digest, result FROM procedure_commands
                 WHERE campaign_id = ? AND command_id = ?",
                [campaign_id, command_id],
                |row| {
                    let result_raw: String = row.get(1)?;
                    let result: Value = serde_json::from_str(&result_raw).map_err(|err| {
                        rusqlite::Error::FromSqlConversionFailure(
                            1,
                            rusqlite::types::Type::Text,
                            Box::new(err),
                        )
                    })?;
                    Ok(serde_json::json!({
                        "digest": row.get::<_, String>(0)?,
                        "result": result,
                    }))
                },
            )
            .optional()
            .map_err(|err| err.to_string())
    }

    pub fn remember_seated_command(
        &mut self,
        campaign_id: &str,
        command_id: &str,
        kind: &str,
        digest: &str,
        result: &Value,
    ) -> Result<(), String> {
        let payload = serde_json::to_string(result).map_err(|err| err.to_string())?;
        self.with_write(|conn| {
            conn.execute(
                "INSERT INTO procedure_commands
                 (campaign_id, command_id, kind, request_digest, result, receipt)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![campaign_id, command_id, kind, digest, payload, command_id],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    /// Connection borrowed by Archive when both share one campaign file.
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Release the SQLite handle. An open hold is rolled back first so a close
    /// cannot commit a half-written campaign. A failed close returns the store
    /// still open.
    pub fn close(mut self) -> Result<(), Box<(Self, String)>> {
        if let Err(err) = self.rollback_hold() {
            return Err(Box::new((self, err)));
        }
        let Store {
            conn,
            path,
            mirror,
            tx_hold,
            writer,
        } = self;
        match conn.close() {
            Ok(()) => Ok(()),
            Err((conn, err)) => Err(Box::new((
                Store {
                    conn,
                    path,
                    mirror,
                    tx_hold,
                    writer,
                },
                err.to_string(),
            ))),
        }
    }
}

fn save_campaign(tx: &Connection, campaign: &CampaignRecord) -> Result<(), String> {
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

fn upsert_entity(tx: &Connection, campaign_id: &str, entity: &EntityRecord) -> Result<(), String> {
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
    tx: &Connection,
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
    iso_utc(secs)
}

/// UTC timestamp matching Python `time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())`.
fn iso_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let tod = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = tod / 3_600;
    let minute = (tod % 3_600) / 60;
    let second = tod % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn normalize_unix_timestamps(tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
    const TABLES: &[(&str, &str)] = &[
        ("scenario_versions", "captured_at"),
        ("action_log", "ts"),
        ("event_log", "ts"),
        ("roll_log", "ts"),
        ("campaigns", "created_at"),
        ("campaigns", "updated_at"),
    ];
    for (table, column) in TABLES {
        let sql = format!(
            "UPDATE {table}
             SET {column} = strftime('%Y-%m-%dT%H:%M:%SZ', CAST({column} AS INTEGER), 'unixepoch')
             WHERE {column} GLOB '[0-9]*' AND {column} NOT LIKE '%-%' AND {column} NOT LIKE '%T%'"
        );
        match tx.execute(&sql, []) {
            Ok(_) => {}
            Err(err) => {
                let message = err.to_string();
                if message.contains("no such table") || message.contains("no such column") {
                    continue;
                }
                return Err(message);
            }
        }
    }
    Ok(())
}

/// Howard Hinnant's civil-from-days, Unix epoch.
fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year as i32, m as u32, d as u32)
}

fn campaign_columns(
    tx: &rusqlite::Transaction<'_>,
) -> Result<std::collections::HashSet<String>, String> {
    let mut stmt = tx
        .prepare("PRAGMA table_info(campaigns)")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| err.to_string())?;
    let mut cols = std::collections::HashSet::new();
    for row in rows {
        cols.insert(row.map_err(|err| err.to_string())?);
    }
    Ok(cols)
}

fn migrate_to_v2(tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
    let cols = campaign_columns(tx)?;
    if !cols.contains("play_source") {
        tx.execute(
            "ALTER TABLE campaigns ADD COLUMN play_source TEXT NOT NULL DEFAULT 'unknown'",
            [],
        )
        .map_err(|err| err.to_string())?;
    }
    if !cols.contains("scenario_revision") {
        tx.execute(
            "ALTER TABLE campaigns ADD COLUMN scenario_revision TEXT",
            [],
        )
        .map_err(|err| err.to_string())?;
    }
    if !cols.contains("seed") {
        tx.execute("ALTER TABLE campaigns ADD COLUMN seed INTEGER", [])
            .map_err(|err| err.to_string())?;
    }
    if !cols.contains("deterministic") {
        tx.execute(
            "ALTER TABLE campaigns ADD COLUMN deterministic INTEGER NOT NULL DEFAULT 1",
            [],
        )
        .map_err(|err| err.to_string())?;
    }
    if !cols.contains("procedure_state") {
        tx.execute("ALTER TABLE campaigns ADD COLUMN procedure_state TEXT", [])
            .map_err(|err| err.to_string())?;
    }
    if !cols.contains("roller_state") {
        tx.execute("ALTER TABLE campaigns ADD COLUMN roller_state TEXT", [])
            .map_err(|err| err.to_string())?;
    }
    if !cols.contains("runtime") {
        tx.execute("ALTER TABLE campaigns ADD COLUMN runtime TEXT", [])
            .map_err(|err| err.to_string())?;
    }
    tx.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS scenario_versions (
            revision TEXT PRIMARY KEY,
            scenario_id TEXT NOT NULL,
            captured_at TEXT NOT NULL,
            source TEXT NOT NULL DEFAULT 'play',
            document TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS action_log (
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
        CREATE TABLE IF NOT EXISTS entities (
            id TEXT NOT NULL,
            campaign_id TEXT NOT NULL,
            kind TEXT NOT NULL,
            name TEXT NOT NULL,
            data TEXT NOT NULL,
            PRIMARY KEY (id, campaign_id)
        );
        CREATE TABLE IF NOT EXISTS event_log (
            id TEXT PRIMARY KEY,
            campaign_id TEXT NOT NULL,
            ts TEXT NOT NULL,
            type TEXT NOT NULL,
            payload TEXT NOT NULL DEFAULT '{}'
        );
        CREATE TABLE IF NOT EXISTS roll_log (
            id TEXT PRIMARY KEY,
            campaign_id TEXT NOT NULL,
            ts TEXT NOT NULL,
            actor TEXT,
            formula TEXT,
            total INTEGER,
            dice TEXT,
            modifier INTEGER,
            purpose TEXT,
            outcome TEXT
        );
        "#,
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn migrate_to_v3(tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
    tx.execute_batch(
        r#"
        CREATE INDEX IF NOT EXISTS campaigns_stats
            ON campaigns(scenario_id, updated_at DESC);
        CREATE INDEX IF NOT EXISTS scenario_versions_stats
            ON scenario_versions(scenario_id, captured_at DESC);
        CREATE INDEX IF NOT EXISTS event_log_stats ON event_log(campaign_id, type);
        CREATE INDEX IF NOT EXISTS roll_log_stats ON roll_log(campaign_id, outcome);
        "#,
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn ensure_stats_tables(tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
    tx.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS scenario_versions (
            revision TEXT PRIMARY KEY,
            scenario_id TEXT NOT NULL,
            captured_at TEXT NOT NULL,
            source TEXT NOT NULL DEFAULT 'play',
            document TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS action_log (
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
        CREATE TABLE IF NOT EXISTS event_log (
            id TEXT PRIMARY KEY,
            campaign_id TEXT NOT NULL,
            ts TEXT NOT NULL,
            type TEXT NOT NULL,
            payload TEXT NOT NULL DEFAULT '{}'
        );
        CREATE TABLE IF NOT EXISTS campaign_package_pins (
            campaign_id TEXT PRIMARY KEY,
            pin TEXT NOT NULL,
            previous TEXT
        );
        "#,
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn ensure_procedure_tables(tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
    tx.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS procedure_plans (
            digest TEXT PRIMARY KEY,
            compiler INTEGER NOT NULL,
            catalogue TEXT NOT NULL,
            document TEXT NOT NULL,
            source TEXT NOT NULL,
            operations TEXT NOT NULL,
            scenario_digest TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS procedure_sessions (
            campaign_id TEXT PRIMARY KEY,
            digest TEXT NOT NULL,
            sequence INTEGER NOT NULL,
            phase TEXT NOT NULL,
            session TEXT NOT NULL,
            random_state TEXT NOT NULL,
            budgets TEXT NOT NULL,
            executor TEXT NOT NULL DEFAULT 'python'
        );
        CREATE TABLE IF NOT EXISTS procedure_commands (
            campaign_id TEXT NOT NULL,
            command_id TEXT NOT NULL,
            kind TEXT NOT NULL,
            request_digest TEXT NOT NULL,
            result TEXT NOT NULL,
            receipt TEXT NOT NULL,
            PRIMARY KEY (campaign_id, command_id)
        );
        CREATE TABLE IF NOT EXISTS procedure_events (
            campaign_id TEXT NOT NULL,
            seq INTEGER NOT NULL,
            ordinal INTEGER NOT NULL,
            visibility TEXT NOT NULL,
            body TEXT NOT NULL,
            PRIMARY KEY (campaign_id, seq, ordinal)
        );
        CREATE TABLE IF NOT EXISTS procedure_outbox (
            event_id TEXT NOT NULL,
            sink TEXT NOT NULL,
            state TEXT NOT NULL,
            PRIMARY KEY (event_id, sink)
        );
        "#,
    )
    .map_err(|err| err.to_string())?;
    ensure_executor_column(tx)?;
    Ok(())
}

fn ensure_executor_column(tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
    let mut stmt = tx
        .prepare("PRAGMA table_info(procedure_sessions)")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| err.to_string())?;
    let mut names = std::collections::HashSet::new();
    for row in rows {
        names.insert(row.map_err(|err| err.to_string())?);
    }
    if names.is_empty() {
        return Ok(());
    }
    if !names.contains("executor") {
        tx.execute(
            "ALTER TABLE procedure_sessions ADD COLUMN executor TEXT NOT NULL DEFAULT 'python'",
            [],
        )
        .map_err(|err| err.to_string())?;
    }
    tx.execute(
        "UPDATE procedure_sessions SET executor = 'python' WHERE executor IS NULL OR executor = ''",
        [],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn canonical_json(value: &Value) -> String {
    python_json(value, true)
}

/// Python `json.dumps(document, sort_keys=True, default=str)` used when storing a version.
fn python_stored_json(value: &Value) -> String {
    python_json(value, false)
}

fn python_json(value: &Value, compact: bool) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut parts = Vec::with_capacity(keys.len());
            for key in keys {
                let rendered = format!(
                    "{}:{}{}",
                    python_string(key),
                    if compact { "" } else { " " },
                    python_json(&map[key], compact)
                );
                parts.push(rendered);
            }
            let sep = if compact { "," } else { ", " };
            format!("{{{}}}", parts.join(sep))
        }
        Value::Array(rows) => {
            let parts: Vec<String> = rows.iter().map(|row| python_json(row, compact)).collect();
            let sep = if compact { "," } else { ", " };
            format!("[{}]", parts.join(sep))
        }
        Value::String(text) => python_string(text),
        Value::Number(number) => python_number(number),
        Value::Bool(true) => "true".into(),
        Value::Bool(false) => "false".into(),
        Value::Null => "null".into(),
    }
}

fn python_string(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || (c as u32) == 0x7f => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c if (c as u32) < 0x80 => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
    out
}

fn python_number(number: &serde_json::Number) -> String {
    if let Some(value) = number.as_i64() {
        return value.to_string();
    }
    if let Some(value) = number.as_u64() {
        return value.to_string();
    }
    let Some(value) = number.as_f64() else {
        return number.to_string();
    };
    python_float(value)
}

fn python_float(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value.is_sign_positive() {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    let raw = serde_json::Number::from_f64(value)
        .map(|number| number.to_string())
        .unwrap_or_else(|| value.to_string());
    python_float_repr(&raw)
}

/// Pad a scientific exponent to two digits, matching CPython `float.__repr__`.
fn python_float_repr(raw: &str) -> String {
    let Some(index) = raw.find(['e', 'E']) else {
        if raw.contains('.') {
            return raw.to_string();
        }
        return format!("{raw}.0");
    };
    let (mantissa, exponent) = raw.split_at(index);
    let exponent = &exponent[1..];
    let (sign, digits) = if let Some(rest) = exponent.strip_prefix('+') {
        ('+', rest)
    } else if let Some(rest) = exponent.strip_prefix('-') {
        ('-', rest)
    } else {
        ('+', exponent)
    };
    let padded = if digits.len() >= 2 {
        digits.to_string()
    } else {
        format!("{digits:0>2}")
    };
    format!("{mantissa}e{sign}{padded}")
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

fn ensure_action_receipt_column(tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
    let mut stmt = tx
        .prepare("PRAGMA table_info(action_log)")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| err.to_string())?;
    let mut has_receipt = false;
    for row in rows {
        if row.map_err(|err| err.to_string())? == "receipt" {
            has_receipt = true;
            break;
        }
    }
    if !has_receipt {
        tx.execute("ALTER TABLE action_log ADD COLUMN receipt TEXT", [])
            .map_err(|err| err.to_string())?;
    }
    Ok(())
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
                "harbour",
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
             VALUES ('other', 'square', 'harbour', 'active', '2026', '2026', 'square')",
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
        assert_eq!(played.ruleset, "harbour");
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
             VALUES ('future', 'square', 'harbour', 'active', '2026', '2026', 'square');",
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
                ('played', 'square', 'harbour', 'active', '2026', '2026', 'square', '{}', NULL),
                ('other', 'square', 'harbour', 'active', '2026', '2026', 'square', '{}', NULL);
            INSERT INTO entities (id, campaign_id, kind, name, data)
            VALUES ('pc', 'played', 'pc', 'Vessa', '{"hp":10,"max_hp":12}');
            "#,
        )
        .unwrap();
    }

    #[test]
    fn an_old_schema_migrates_and_keeps_the_campaign() {
        let path = temp_db("v1-migrate");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            r#"
            PRAGMA user_version=1;
            CREATE TABLE campaigns (
                id TEXT PRIMARY KEY,
                scenario_id TEXT NOT NULL,
                ruleset TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'active',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                current_location TEXT,
                objectives TEXT NOT NULL DEFAULT '{}'
            );
            INSERT INTO campaigns
                (id, scenario_id, ruleset, created_at, updated_at, current_location)
            VALUES
                ('legacy', 'square', 'harbour', '2020', '2020', 'square'),
                ('other', 'square', 'harbour', '2020', '2020', 'keep');
            "#,
        )
        .unwrap();
        drop(conn);

        let mut store = Store::open(path.to_str().unwrap()).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        let legacy = store.load_campaign("legacy").unwrap();
        assert_eq!(legacy.ruleset, "harbour");
        assert_eq!(legacy.current_location.as_deref(), Some("square"));
        assert_eq!(legacy.procedure_state, json!({}));
        assert!(legacy.roller_state.is_none());
        let other = store.load_campaign("other").unwrap();
        assert_eq!(other.current_location.as_deref(), Some("keep"));

        let mut campaign = legacy.clone();
        campaign.procedure_state = json!({"pending": {"decision": "d1"}});
        campaign.roller_state = Some(json!({"seed": 7}));
        store
            .commit_outcome(
                &campaign,
                &[],
                &json!({"type": "kernel_action", "action": "search"}),
                &json!({"id": "rcpt-legacy", "ok": true}),
            )
            .unwrap();
        assert_eq!(
            store.load_campaign("legacy").unwrap().roller_state.unwrap()["seed"],
            json!(7)
        );
        assert_eq!(
            store.load_action_receipts("legacy").unwrap()[0]
                .as_ref()
                .unwrap()["id"],
            json!("rcpt-legacy")
        );
        assert_eq!(
            store
                .load_campaign("other")
                .unwrap()
                .current_location
                .as_deref(),
            Some("keep")
        );
        let _ = std::fs::remove_file(&path);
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

    struct CountingMirror {
        calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        fail: bool,
    }

    impl GraphMirror for CountingMirror {
        fn sync_campaign(
            &mut self,
            campaign: &CampaignRecord,
            entities: &[EntityRecord],
        ) -> Result<(), String> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            assert_eq!(campaign.id, "played");
            assert_eq!(entities[0].data["hp"], json!(9));
            if self.fail {
                Err("mirror offline".into())
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn a_missing_or_failing_mirror_leaves_the_sqlite_result_alone() {
        let path = temp_db("mirror-neutral");
        write_open_table(&path);
        let mut store = Store::open(path.to_str().unwrap()).unwrap();
        let other_before = store.load_campaign("other").unwrap();
        let mut campaign = store.load_campaign("played").unwrap();
        campaign.procedure_state = json!({"pending": {"decision": "d1"}});
        campaign.roller_state = Some(json!({"seed": 3}));
        let entities = vec![EntityRecord {
            id: "pc".into(),
            kind: "pc".into(),
            name: "Vessa".into(),
            data: json!({"hp": 9, "max_hp": 12}),
        }];
        let spec = json!({"type": "kernel_action", "action": "search"});
        let receipt = json!({"id": "rcpt-mirror", "ok": true});

        store
            .commit_outcome(&campaign, &entities, &spec, &receipt)
            .unwrap();
        let without_mirror = store.load_campaign("played").unwrap();
        let without_entities = store.load_entities("played").unwrap();
        let without_receipts = store.load_action_receipts("played").unwrap();
        assert_eq!(without_receipts.len(), 1);
        assert_eq!(store.load_campaign("other").unwrap(), other_before);

        let path_fail = temp_db("mirror-fail");
        write_open_table(&path_fail);
        let mut failing = Store::open(path_fail.to_str().unwrap()).unwrap();
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        failing.set_mirror(Some(Box::new(CountingMirror {
            calls: calls.clone(),
            fail: true,
        })));
        failing
            .commit_outcome(&campaign, &entities, &spec, &receipt)
            .unwrap();
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(failing.load_campaign("played").unwrap(), without_mirror);
        assert_eq!(failing.load_entities("played").unwrap(), without_entities);
        assert_eq!(
            failing.load_action_receipts("played").unwrap(),
            without_receipts
        );
        assert_eq!(failing.load_campaign("other").unwrap(), other_before);

        let path_ok = temp_db("mirror-ok");
        write_open_table(&path_ok);
        let mut working = Store::open(path_ok.to_str().unwrap()).unwrap();
        let ok_calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        working.set_mirror(Some(Box::new(CountingMirror {
            calls: ok_calls.clone(),
            fail: false,
        })));
        working
            .commit_outcome(&campaign, &entities, &spec, &receipt)
            .unwrap();
        assert_eq!(ok_calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(working.load_campaign("played").unwrap(), without_mirror);
        assert_eq!(working.load_entities("played").unwrap(), without_entities);
        assert_eq!(
            working.load_action_receipts("played").unwrap(),
            without_receipts
        );
        assert_eq!(working.load_campaign("other").unwrap(), other_before);

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&path_fail);
        let _ = std::fs::remove_file(&path_ok);
    }

    #[test]
    fn historical_revision_encoding_matches_python_json() {
        let cafe = json!({"id": "cafe", "note": "naïve", "title": "Café"});
        assert_eq!(
            Store::content_revision(&cafe).unwrap(),
            "4d37eda12ff6761209c064dd9e38432f0338fb01389ba35348f8f7861a9414a1"
        );
        let emoji = json!({"t": "😀"});
        let python = {
            use sha2::{Digest, Sha256};
            let digest = Sha256::digest(br#"{"t":"\ud83d\ude00"}"#);
            hex_lower(&digest)
        };
        assert_eq!(Store::content_revision(&emoji).unwrap(), python);
        let tiny = json!({"n": 1e-7});
        assert_eq!(canonical_json(&tiny), r#"{"n":1e-07}"#);
    }

    #[test]
    fn version_timestamps_use_iso_utc_and_sort_newest_first() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(1_767_000_000), "2025-12-29T09:20:00Z");
        let path = temp_db("version-order");
        let mut store = Store::open(path.to_str().unwrap()).unwrap();
        store
            .upsert_scenario_version("square", &json!({"id": "square", "n": 1}), "save", None)
            .unwrap();
        store
            .upsert_scenario_version("square", &json!({"id": "square", "n": 2}), "play", None)
            .unwrap();
        let mut stmt = store
            .connection()
            .prepare(
                "SELECT captured_at FROM scenario_versions WHERE scenario_id='square' ORDER BY captured_at DESC",
            )
            .unwrap();
        let stamps: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(|row| row.unwrap())
            .collect();
        assert_eq!(stamps.len(), 2);
        for captured in &stamps {
            assert!(
                captured.contains('T') && captured.ends_with('Z'),
                "{captured}"
            );
        }
        assert!(stamps[0] >= stamps[1]);
        store
            .connection()
            .execute(
                "UPDATE scenario_versions SET captured_at='1700000000' WHERE source='save'",
                [],
            )
            .unwrap();
        drop(stmt);
        drop(store);
        let reopened = Store::open(path.to_str().unwrap()).unwrap();
        let converted: String = reopened
            .connection()
            .query_row(
                "SELECT captured_at FROM scenario_versions WHERE source='save'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(converted, "2023-11-14T22:13:20Z");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn close_rolls_back_an_open_hold_and_releases_the_file() {
        let path = temp_db("close-hold");
        let mut store = Store::open(path.to_str().unwrap()).unwrap();
        store
            .save_snapshot(&json!({
                "id": "played",
                "scenario_id": "square",
                "ruleset": "harbour",
                "current_location": "square",
                "entities": {},
            }))
            .unwrap();
        store
            .save_snapshot(&json!({
                "id": "other",
                "scenario_id": "square",
                "ruleset": "harbour",
                "current_location": "gate",
                "entities": {},
            }))
            .unwrap();
        store.begin_immediate().unwrap();
        store
            .save_snapshot(&json!({
                "id": "played",
                "scenario_id": "square",
                "ruleset": "harbour",
                "current_location": "cellar",
                "entities": {},
            }))
            .unwrap();
        store.close().unwrap();
        let reopened = Store::open(path.to_str().unwrap()).unwrap();
        assert_eq!(
            reopened.load_snapshot("played").unwrap()["current_location"],
            json!("square")
        );
        assert_eq!(
            reopened.load_snapshot("other").unwrap()["current_location"],
            json!("gate")
        );
        reopened.close().unwrap();
        let _ = std::fs::remove_file(&path);
        let wal = format!("{}-wal", path.display());
        let shm = format!("{}-shm", path.display());
        let _ = std::fs::remove_file(wal);
        let _ = std::fs::remove_file(shm);
    }

    fn package_row(
        kind: &str,
        item_id: &str,
        version: i64,
        sha: &str,
    ) -> crate::packages::InstalledPackage {
        crate::packages::InstalledPackage {
            listing_key: format!("{kind}:{item_id}"),
            kind: kind.into(),
            item_id: item_id.into(),
            version,
            sha256: sha.into(),
        }
    }

    #[test]
    fn a_campaign_keeps_its_package_pin_when_an_upgrade_is_refused() {
        let mut store = Store::open(":memory:").unwrap();
        let pin = crate::packages::decide_campaign_pin(
            "played",
            &package_row("scenario", "fog-chapel", 2, "s2"),
            &package_row("ruleset", "harbour", 2, "r2"),
        )
        .unwrap();
        store.pin_campaign_packages(&pin).unwrap();

        let manifest = crate::packages::parse_manifest(&json!({
            "format": 1,
            "kind": "scenario",
            "item_id": "fog-chapel",
            "main": "fog.yaml",
            "version": 3,
            "ruleset": "harbour",
            "dependencies": [{ "kind": "ruleset", "item_id": "harbour", "version": 2 }]
        }))
        .unwrap();
        let err = store
            .upgrade_campaign_packages(
                "played",
                &package_row("scenario", "fog-chapel", 3, "s3"),
                &package_row("ruleset", "harbour", 2, "r2"),
                &[],
                &manifest,
                true,
            )
            .unwrap_err();
        assert!(err.contains("harbour"), "{err}");
        let held = store.load_campaign_package_pin("played").unwrap().unwrap();
        assert_eq!(held.scenario.version, 2);
        assert_eq!(held.scenario.sha256, "s2");

        let upgraded = store
            .upgrade_campaign_packages(
                "played",
                &package_row("scenario", "fog-chapel", 3, "s3"),
                &package_row("ruleset", "harbour", 2, "r2"),
                &[crate::packages::Available {
                    kind: "ruleset".into(),
                    item_id: "harbour".into(),
                    version: 2,
                    catalog: false,
                }],
                &manifest,
                true,
            )
            .unwrap();
        assert_eq!(upgraded.scenario.version, 3);
        let restored = store.rollback_campaign_packages("played").unwrap();
        assert_eq!(restored.scenario.version, 2);
        store.close().unwrap();
    }

    #[test]
    fn a_saved_campaign_pin_survives_reopen() {
        let path = temp_db("package-pin");
        let mut store = Store::open(path.to_str().unwrap()).unwrap();
        let pin = crate::packages::decide_campaign_pin(
            "played",
            &package_row("scenario", "fog-chapel", 2, "s2"),
            &package_row("ruleset", "harbour", 1, "r1"),
        )
        .unwrap();
        store.pin_campaign_packages(&pin).unwrap();
        store.close().unwrap();
        let reopened = Store::open(path.to_str().unwrap()).unwrap();
        let held = reopened
            .load_campaign_package_pin("played")
            .unwrap()
            .unwrap();
        assert_eq!(held.scenario.version, 2);
        assert_eq!(held.ruleset.version, 1);
        reopened.close().unwrap();
        let _ = std::fs::remove_file(&path);
        let wal = format!("{}-wal", path.display());
        let shm = format!("{}-shm", path.display());
        let _ = std::fs::remove_file(wal);
        let _ = std::fs::remove_file(shm);
    }
}
