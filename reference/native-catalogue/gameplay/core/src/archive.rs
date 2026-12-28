//! Procedure Archive: plans, sessions, commands, events, and outbox.
//!
//! Shares the campaign SQLite file with [`crate::store::Store`]. One writer
//! during transition: callers serialise Archive and Store commits on the same
//! path.

use crate::store::{supported_schema, Store};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde_json::Value;

/// Procedure history on a campaign database.
pub struct Archive {
    conn: Connection,
    path: String,
    isolated: bool,
}

impl std::fmt::Debug for Archive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Archive")
            .field("path", &self.path)
            .field("isolated", &self.isolated)
            .finish()
    }
}

impl Archive {
    /// Open or create an isolated archive database at `path`.
    pub fn open(path: &str) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|err| err.to_string())?;
        supported_schema(&conn, path)?;
        let mut archive = Self {
            conn,
            path: path.to_string(),
            isolated: true,
        };
        archive.migrate()?;
        Ok(archive)
    }

    /// Attach Archive tables to an open Store connection (one writer).
    pub fn on_store(store: &mut Store) -> Result<StoreArchive<'_>, String> {
        {
            let tx = store
                .connection_mut()
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|err| err.to_string())?;
            migrate_tables(&tx)?;
            tx.commit().map_err(|err| err.to_string())?;
        }
        Ok(StoreArchive { store })
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn isolated(&self) -> bool {
        self.isolated
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// Release the SQLite handle. An open transaction is rolled back first so a
    /// close cannot commit a half-written archive. A failed close returns the
    /// archive still open.
    pub fn close(self) -> Result<(), Box<(Self, String)>> {
        if !self.conn.is_autocommit() {
            if let Err(err) = self.conn.execute_batch("ROLLBACK") {
                return Err(Box::new((self, err.to_string())));
            }
        }
        let Archive {
            conn,
            path,
            isolated,
        } = self;
        match conn.close() {
            Ok(()) => Ok(()),
            Err((conn, err)) => Err(Box::new((
                Archive {
                    conn,
                    path,
                    isolated,
                },
                err.to_string(),
            ))),
        }
    }

    fn migrate(&mut self) -> Result<(), String> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|err| err.to_string())?;
        supported_schema(&tx, &self.path)?;
        migrate_tables(&tx)?;
        tx.commit().map_err(|err| err.to_string())?;
        Ok(())
    }

    pub fn put_plan(&mut self, published: &Value) -> Result<(), String> {
        put_plan(&self.conn, published)
    }

    pub fn plan_document(&self, digest: &str) -> Result<Option<Value>, String> {
        plan_document(&self.conn, digest)
    }

    pub fn note_command(&mut self, campaign_id: &str, command_row: &Value) -> Result<(), String> {
        note_command(&self.conn, campaign_id, command_row)
    }

    pub fn command(&self, campaign_id: &str, command_id: &str) -> Result<Option<Value>, String> {
        command(&self.conn, campaign_id, command_id)
    }

    pub fn session(&self, campaign_id: &str) -> Result<Option<Value>, String> {
        session(&self.conn, campaign_id)
    }

    pub fn put_session(&mut self, campaign_id: &str, session_row: &Value) -> Result<(), String> {
        put_session(&self.conn, campaign_id, session_row)
    }

    pub fn events(&self, campaign_id: &str, seq: i64) -> Result<Vec<Value>, String> {
        events_conn(&self.conn, campaign_id, seq)
    }

    pub fn commands_of_kind(&self, campaign_id: &str, kind: &str) -> Result<Vec<Value>, String> {
        commands_of_kind_conn(&self.conn, campaign_id, kind)
    }

    pub fn stored_executor(&self, campaign_id: &str) -> Result<Option<String>, String> {
        stored_executor(&self.conn, campaign_id)
    }

    pub fn commit_turn(
        &mut self,
        campaign_id: &str,
        session_row: &Value,
        command_row: &Value,
        events: &[Value],
        pending: Option<&Value>,
        crash: bool,
    ) -> Result<(), String> {
        commit_turn(
            &mut self.conn,
            campaign_id,
            session_row,
            command_row,
            events,
            pending,
            crash,
        )
    }

    pub fn seed_session(
        &mut self,
        campaign_id: &str,
        digest: &str,
        executor: &str,
        budgets: &Value,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO procedure_sessions
                 (campaign_id, digest, sequence, phase, session, random_state, budgets, executor)
                 VALUES (?1, ?2, 1, 'completed', '{}', '{}', ?3, ?4)",
                rusqlite::params![
                    campaign_id,
                    digest,
                    serde_json::to_string(budgets).map_err(|err| err.to_string())?,
                    executor
                ],
            )
            .map_err(|err| err.to_string())?;
        Ok(())
    }

    pub fn acknowledge(&mut self, event_id: &str, sink: &str) -> Result<String, String> {
        acknowledge(&self.conn, event_id, sink)
    }

    pub fn counts(&self) -> Result<Value, String> {
        counts(&self.conn)
    }
}

/// Archive operations on a Store's connection.
pub struct StoreArchive<'a> {
    store: &'a mut Store,
}

impl StoreArchive<'_> {
    pub fn put_plan(&mut self, published: &Value) -> Result<(), String> {
        put_plan(self.store.connection(), published)
    }

    pub fn plan_document(&self, digest: &str) -> Result<Option<Value>, String> {
        plan_document(self.store.connection(), digest)
    }

    pub fn note_command(&mut self, campaign_id: &str, command_row: &Value) -> Result<(), String> {
        note_command(self.store.connection(), campaign_id, command_row)
    }

    pub fn command(&self, campaign_id: &str, command_id: &str) -> Result<Option<Value>, String> {
        command(self.store.connection(), campaign_id, command_id)
    }

    pub fn session(&self, campaign_id: &str) -> Result<Option<Value>, String> {
        session(self.store.connection(), campaign_id)
    }

    pub fn put_session(&mut self, campaign_id: &str, session_row: &Value) -> Result<(), String> {
        put_session(self.store.connection(), campaign_id, session_row)
    }

    pub fn events(&self, campaign_id: &str, seq: i64) -> Result<Vec<Value>, String> {
        events_conn(self.store.connection(), campaign_id, seq)
    }

    pub fn commands_of_kind(&self, campaign_id: &str, kind: &str) -> Result<Vec<Value>, String> {
        commands_of_kind_conn(self.store.connection(), campaign_id, kind)
    }

    pub fn stored_executor(&self, campaign_id: &str) -> Result<Option<String>, String> {
        stored_executor(self.store.connection(), campaign_id)
    }

    pub fn commit_turn(
        &mut self,
        campaign_id: &str,
        session_row: &Value,
        command_row: &Value,
        events: &[Value],
        pending: Option<&Value>,
        crash: bool,
    ) -> Result<(), String> {
        commit_turn(
            self.store.connection_mut(),
            campaign_id,
            session_row,
            command_row,
            events,
            pending,
            crash,
        )
    }

    pub fn acknowledge(&mut self, event_id: &str, sink: &str) -> Result<String, String> {
        acknowledge(self.store.connection(), event_id, sink)
    }

    pub fn counts(&self) -> Result<Value, String> {
        counts(self.store.connection())
    }
}

fn migrate_tables(tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
    tx.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS procedure_plans (
            digest TEXT PRIMARY KEY,
            compiler INTEGER NOT NULL,
            catalogue TEXT NOT NULL,
            document TEXT NOT NULL,
            source TEXT NOT NULL,
            operations TEXT NOT NULL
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
    ensure_executor(tx)?;
    ensure_plan_scenario_digest(tx)?;
    Ok(())
}

fn ensure_executor(tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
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

fn ensure_plan_scenario_digest(tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
    let mut stmt = tx
        .prepare("PRAGMA table_info(procedure_plans)")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| err.to_string())?;
    let mut names = std::collections::HashSet::new();
    for row in rows {
        names.insert(row.map_err(|err| err.to_string())?);
    }
    if names.is_empty() || names.contains("scenario_digest") {
        return Ok(());
    }
    tx.execute(
        "ALTER TABLE procedure_plans ADD COLUMN scenario_digest TEXT NOT NULL DEFAULT ''",
        [],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn put_plan(conn: &Connection, published: &Value) -> Result<(), String> {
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
        Some(other) => serde_json::to_string(other).map_err(|err| err.to_string())?,
        None => String::new(),
    };
    let document = plan.get("document").cloned().unwrap_or(Value::Null);
    let source = plan.get("source").cloned().unwrap_or(Value::Null);
    let operations = plan.get("operations").cloned().unwrap_or(Value::Null);
    conn.execute(
        "INSERT OR IGNORE INTO procedure_plans
         (digest, compiler, catalogue, document, source, operations)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![
            digest,
            compiler,
            catalogue,
            serde_json::to_string(&document).map_err(|err| err.to_string())?,
            serde_json::to_string(&source).map_err(|err| err.to_string())?,
            serde_json::to_string(&operations).map_err(|err| err.to_string())?,
        ],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

pub(crate) fn plan_document_conn(conn: &Connection, digest: &str) -> Result<Option<Value>, String> {
    plan_document(conn, digest)
}

pub(crate) fn events_conn(
    conn: &Connection,
    campaign_id: &str,
    seq: i64,
) -> Result<Vec<Value>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT body FROM procedure_events
             WHERE campaign_id = ?1 AND seq = ?2
             ORDER BY ordinal",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![campaign_id, seq], |row| {
            let raw: String = row.get(0)?;
            serde_json::from_str(&raw).map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(err),
                )
            })
        })
        .map_err(|err| err.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|err| err.to_string())?);
    }
    Ok(out)
}

pub(crate) fn commands_of_kind_conn(
    conn: &Connection,
    campaign_id: &str,
    kind: &str,
) -> Result<Vec<Value>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT command_id, kind, request_digest, result, receipt
             FROM procedure_commands
             WHERE campaign_id = ?1 AND kind = ?2
             ORDER BY command_id",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![campaign_id, kind], |row| {
            let result_raw: String = row.get(3)?;
            let result: Value = serde_json::from_str(&result_raw).map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    3,
                    rusqlite::types::Type::Text,
                    Box::new(err),
                )
            })?;
            Ok(serde_json::json!({
                "command_id": row.get::<_, String>(0)?,
                "kind": row.get::<_, String>(1)?,
                "request": row.get::<_, String>(2)?,
                "result": result,
                "receipt": row.get::<_, String>(4)?,
            }))
        })
        .map_err(|err| err.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|err| err.to_string())?);
    }
    Ok(out)
}

fn plan_document(conn: &Connection, digest: &str) -> Result<Option<Value>, String> {
    conn.query_row(
        "SELECT document FROM procedure_plans WHERE digest = ?",
        [digest],
        |row| {
            let raw: String = row.get(0)?;
            serde_json::from_str(&raw).map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(err),
                )
            })
        },
    )
    .optional()
    .map_err(|err| err.to_string())
}

fn note_command(conn: &Connection, campaign_id: &str, command_row: &Value) -> Result<(), String> {
    let command_id = required_str(command_row, "command_id")?;
    let kind = required_str(command_row, "kind")?;
    let request = required_str(command_row, "request")?;
    let stored = command_row.get("stored").cloned().unwrap_or(Value::Null);
    let receipt = required_str(command_row, "receipt")?;
    conn.execute(
        "INSERT INTO procedure_commands
         (campaign_id, command_id, kind, request_digest, result, receipt)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![
            campaign_id,
            command_id,
            kind,
            request,
            serde_json::to_string(&stored).map_err(|err| err.to_string())?,
            receipt,
        ],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn command(
    conn: &Connection,
    campaign_id: &str,
    command_id: &str,
) -> Result<Option<Value>, String> {
    conn.query_row(
        "SELECT request_digest, result, receipt FROM procedure_commands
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
                "request": row.get::<_, String>(0)?,
                "result": result,
                "receipt": row.get::<_, String>(2)?,
            }))
        },
    )
    .optional()
    .map_err(|err| err.to_string())
}

pub(crate) fn put_session(
    conn: &Connection,
    campaign_id: &str,
    session_row: &Value,
) -> Result<(), String> {
    let digest = session_row
        .get("digest")
        .and_then(Value::as_str)
        .ok_or_else(|| "session digest missing".to_string())?;
    let sequence = session_row
        .get("sequence")
        .and_then(Value::as_i64)
        .ok_or_else(|| "session sequence missing".to_string())?;
    let phase = session_row
        .get("phase")
        .and_then(Value::as_str)
        .unwrap_or("running");
    let session = session_row
        .get("session")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let random_state = session_row
        .get("random_state")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let budgets = session_row
        .get("budgets")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let executor = session_row
        .get("executor")
        .and_then(Value::as_str)
        .unwrap_or("python");
    conn.execute(
        "INSERT INTO procedure_sessions
         (campaign_id, digest, sequence, phase, session, random_state, budgets, executor)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(campaign_id) DO UPDATE SET
            digest = excluded.digest,
            sequence = excluded.sequence,
            phase = excluded.phase,
            session = excluded.session,
            random_state = excluded.random_state,
            budgets = excluded.budgets,
            executor = excluded.executor",
        rusqlite::params![
            campaign_id,
            digest,
            sequence,
            phase,
            serde_json::to_string(&session).map_err(|err| err.to_string())?,
            serde_json::to_string(&random_state).map_err(|err| err.to_string())?,
            serde_json::to_string(&budgets).map_err(|err| err.to_string())?,
            executor
        ],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn session(conn: &Connection, campaign_id: &str) -> Result<Option<Value>, String> {
    conn.query_row(
        "SELECT digest, sequence, phase, session, random_state, budgets, executor
         FROM procedure_sessions WHERE campaign_id = ?",
        [campaign_id],
        |row| {
            Ok(serde_json::json!({
                "digest": row.get::<_, String>(0)?,
                "sequence": row.get::<_, i64>(1)?,
                "phase": row.get::<_, String>(2)?,
                "session": parse_json_row(row.get::<_, String>(3)?)?,
                "random_state": parse_json_row(row.get::<_, String>(4)?)?,
                "budgets": parse_json_row(row.get::<_, String>(5)?)?,
                "executor": row.get::<_, String>(6).unwrap_or_else(|_| "python".into()),
            }))
        },
    )
    .optional()
    .map_err(|err| err.to_string())
}

fn stored_executor(conn: &Connection, campaign_id: &str) -> Result<Option<String>, String> {
    match session(conn, campaign_id)? {
        None => Ok(None),
        Some(row) => Ok(Some(
            row.get("executor")
                .and_then(Value::as_str)
                .unwrap_or("python")
                .to_string(),
        )),
    }
}

fn commit_turn(
    conn: &mut Connection,
    campaign_id: &str,
    session_row: &Value,
    command_row: &Value,
    events: &[Value],
    pending: Option<&Value>,
    crash: bool,
) -> Result<(), String> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| err.to_string())?;
    let command_id = required_str(command_row, "command_id")?;
    let kind = required_str(command_row, "kind")?;
    let request = required_str(command_row, "request")?;
    let stored = command_row.get("stored").cloned().unwrap_or(Value::Null);
    let receipt = required_str(command_row, "receipt")?;
    tx.execute(
        "INSERT INTO procedure_commands
         (campaign_id, command_id, kind, request_digest, result, receipt)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![
            campaign_id,
            command_id,
            kind,
            request,
            serde_json::to_string(&stored).map_err(|err| err.to_string())?,
            receipt,
        ],
    )
    .map_err(|err| err.to_string())?;

    let digest = required_str(session_row, "digest")?;
    let sequence = session_row
        .get("sequence")
        .and_then(Value::as_i64)
        .ok_or_else(|| "session sequence missing".to_string())?;
    let phase = required_str(session_row, "phase")?;
    let session_body = session_row.get("session").cloned().unwrap_or(Value::Null);
    let random_state = session_row
        .get("random_state")
        .cloned()
        .unwrap_or(Value::Null);
    let budgets = session_row.get("budgets").cloned().unwrap_or(Value::Null);
    let executor = session_row
        .get("executor")
        .and_then(Value::as_str)
        .unwrap_or("python");
    tx.execute(
        "INSERT INTO procedure_sessions
         (campaign_id, digest, sequence, phase, session, random_state, budgets, executor)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(campaign_id) DO UPDATE SET
           sequence = excluded.sequence,
           phase = excluded.phase,
           session = excluded.session,
           random_state = excluded.random_state,
           budgets = excluded.budgets,
           executor = excluded.executor",
        rusqlite::params![
            campaign_id,
            digest,
            sequence,
            phase,
            serde_json::to_string(&session_body).map_err(|err| err.to_string())?,
            serde_json::to_string(&random_state).map_err(|err| err.to_string())?,
            serde_json::to_string(&budgets).map_err(|err| err.to_string())?,
            executor,
        ],
    )
    .map_err(|err| err.to_string())?;

    for (ordinal, event) in events.iter().enumerate() {
        let event_id = format!("{campaign_id}:{sequence}:{ordinal}");
        let visibility = event
            .get("visibility")
            .and_then(Value::as_str)
            .unwrap_or("public");
        tx.execute(
            "INSERT INTO procedure_events
             (campaign_id, seq, ordinal, visibility, body)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                campaign_id,
                sequence,
                ordinal as i64,
                visibility,
                serde_json::to_string(event).map_err(|err| err.to_string())?,
            ],
        )
        .map_err(|err| err.to_string())?;
        tx.execute(
            "INSERT INTO procedure_outbox (event_id, sink, state)
             VALUES (?1, 'table', 'pending')",
            [event_id],
        )
        .map_err(|err| err.to_string())?;
    }

    write_pending(&tx, campaign_id, pending)?;
    if crash {
        return Err("crash".into());
    }
    tx.commit().map_err(|err| err.to_string())?;
    Ok(())
}

fn write_pending(
    tx: &rusqlite::Transaction<'_>,
    campaign_id: &str,
    pending: Option<&Value>,
) -> Result<(), String> {
    let Some(pending) = pending else {
        return Ok(());
    };
    if let Some(entity) = pending.get("entity").and_then(Value::as_array) {
        if entity.len() >= 2 {
            let entity_id = entity[0].as_str().unwrap_or("");
            let data = &entity[1];
            tx.execute(
                "UPDATE entities SET data = ?1 WHERE campaign_id = ?2 AND id = ?3",
                rusqlite::params![
                    serde_json::to_string(data).map_err(|err| err.to_string())?,
                    campaign_id,
                    entity_id,
                ],
            )
            .map_err(|err| err.to_string())?;
        }
    }
    if let Some(edge) = pending.get("edge").and_then(Value::as_array) {
        if edge.len() >= 3 {
            let src = edge[0].as_str().unwrap_or("");
            let dst = edge[1].as_str().unwrap_or("");
            let relation = edge[2].as_str().unwrap_or("");
            tx.execute(
                "INSERT INTO edges (campaign_id, src, dst, relation, data)
                 VALUES (?1, ?2, ?3, ?4, '{}')",
                rusqlite::params![campaign_id, src, dst, relation],
            )
            .map_err(|err| err.to_string())?;
        }
    }
    Ok(())
}

fn acknowledge(conn: &Connection, event_id: &str, sink: &str) -> Result<String, String> {
    conn.execute(
        "UPDATE procedure_outbox SET state = 'acked'
         WHERE event_id = ?1 AND sink = ?2",
        rusqlite::params![event_id, sink],
    )
    .map_err(|err| err.to_string())?;
    conn.query_row(
        "SELECT state FROM procedure_outbox WHERE event_id = ? AND sink = ?",
        [event_id, sink],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .map_err(|err| err.to_string())
    .map(|row| row.unwrap_or_default())
}

fn counts(conn: &Connection) -> Result<Value, String> {
    let count = |table: &str| -> Result<i64, String> {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .map_err(|err| err.to_string())
    };
    Ok(serde_json::json!({
        "plans": count("procedure_plans")?,
        "sessions": count("procedure_sessions")?,
        "commands": count("procedure_commands")?,
        "events": count("procedure_events")?,
        "outbox": count("procedure_outbox")?,
    }))
}

fn required_str<'a>(row: &'a Value, key: &str) -> Result<&'a str, String> {
    row.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{key} missing"))
}

fn parse_json_row(raw: String) -> Result<Value, rusqlite::Error> {
    serde_json::from_str(&raw).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    fn temp_db(name: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "enedi-archive-{name}-{}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn commit_turn_crash_leaves_no_command_or_session() {
        let path = temp_db("crash");
        let mut archive = Archive::open(path.to_str().unwrap()).unwrap();
        let session_row = json!({
            "digest": "plan-1",
            "sequence": 1,
            "phase": "open",
            "session": {"frames": []},
            "random_state": {"seed": 1},
            "budgets": {},
            "executor": "rust",
        });
        let command_row = json!({
            "command_id": "cmd-1",
            "kind": "play",
            "request": "digest-1",
            "stored": {"ok": true},
            "receipt": "rcpt-1",
        });
        let err = archive
            .commit_turn(
                "camp",
                &session_row,
                &command_row,
                &[json!({"visibility": "public", "type": "note"})],
                None,
                true,
            )
            .unwrap_err();
        assert_eq!(err, "crash");
        assert!(archive.command("camp", "cmd-1").unwrap().is_none());
        assert!(archive.session("camp").unwrap().is_none());
        assert_eq!(archive.counts().unwrap()["commands"], json!(0));

        archive
            .commit_turn("camp", &session_row, &command_row, &[], None, false)
            .unwrap();
        assert_eq!(
            archive.session("camp").unwrap().unwrap()["executor"],
            json!("rust")
        );
        assert_eq!(
            archive.command("camp", "cmd-1").unwrap().unwrap()["receipt"],
            json!("rcpt-1")
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn close_rolls_back_an_open_write_and_releases_the_file() {
        let path = temp_db("close-hold");
        let mut archive = Archive::open(path.to_str().unwrap()).unwrap();
        archive
            .put_plan(&json!({
                "digest": "plan-kept",
                "plan": {
                    "compiler": 1,
                    "catalogue_digest": "cat",
                    "document": {"procedures": []},
                    "source": {},
                    "operations": [],
                },
            }))
            .unwrap();
        archive
            .connection()
            .execute_batch("BEGIN IMMEDIATE")
            .unwrap();
        archive
            .put_plan(&json!({
                "digest": "plan-open",
                "plan": {
                    "compiler": 1,
                    "catalogue_digest": "cat",
                    "document": {"procedures": ["open"]},
                    "source": {},
                    "operations": [],
                },
            }))
            .unwrap();
        archive.close().unwrap();
        let reopened = Archive::open(path.to_str().unwrap()).unwrap();
        assert_eq!(
            reopened.plan_document("plan-kept").unwrap().unwrap()["procedures"],
            json!([])
        );
        assert!(reopened.plan_document("plan-open").unwrap().is_none());
        reopened.close().unwrap();
        let _ = std::fs::remove_file(&path);
    }
}
