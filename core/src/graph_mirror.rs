//! Production graph mirror on a SQLite sidecar.
//!
//! SQLite campaign rows stay authoritative. This adapter dual-writes entities,
//! edges, facts, knowledge, events, and utterances after a successful commit.
//! A missing or failing mirror never changes the campaign result.

use crate::mirror::GraphMirror;
use crate::store::{CampaignRecord, EntityRecord};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

/// File-backed or in-memory graph sidecar used by the live host.
pub struct SqliteGraphMirror {
    conn: Connection,
    path: String,
    pub last_sync_mode: String,
    pub replace_count: u64,
    pub incremental_count: u64,
}

impl SqliteGraphMirror {
    pub fn open(path: &str) -> Result<Self, String> {
        let conn = if path.is_empty() || path == ":memory:" || path == "mem" {
            Connection::open_in_memory().map_err(|err| err.to_string())?
        } else {
            if let Some(parent) = Path::new(path).parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
                }
            }
            Connection::open(path).map_err(|err| err.to_string())?
        };
        conn.busy_timeout(Duration::from_millis(250))
            .map_err(|err| err.to_string())?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|err| err.to_string())?;
        if path != ":memory:" && path != "mem" && !path.is_empty() {
            conn.pragma_update(None, "journal_mode", "WAL")
                .map_err(|err| err.to_string())?;
        }
        let mirror = Self {
            conn,
            path: path.to_string(),
            last_sync_mode: "noop".into(),
            replace_count: 0,
            incremental_count: 0,
        };
        mirror.ensure_schema()?;
        Ok(mirror)
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// Release the SQLite handle. An open transaction is rolled back first so a
    /// close cannot commit a half-written sidecar. A failed close returns the
    /// mirror still open.
    pub fn close(self) -> Result<(), Box<(Self, String)>> {
        if !self.conn.is_autocommit() {
            if let Err(err) = self.conn.execute_batch("ROLLBACK") {
                return Err(Box::new((self, err.to_string())));
            }
        }
        let SqliteGraphMirror {
            conn,
            path,
            last_sync_mode,
            replace_count,
            incremental_count,
        } = self;
        match conn.close() {
            Ok(()) => Ok(()),
            Err((conn, err)) => Err(Box::new((
                SqliteGraphMirror {
                    conn,
                    path,
                    last_sync_mode,
                    replace_count,
                    incremental_count,
                },
                err.to_string(),
            ))),
        }
    }

    fn ensure_schema(&self) -> Result<(), String> {
        self.conn
            .execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS dm_meta (
                    campaign TEXT PRIMARY KEY,
                    current_location TEXT NOT NULL DEFAULT ''
                );
                CREATE TABLE IF NOT EXISTS dm_entity (
                    campaign TEXT NOT NULL,
                    id TEXT NOT NULL,
                    kind TEXT NOT NULL,
                    name TEXT NOT NULL DEFAULT '',
                    loc TEXT NOT NULL DEFAULT '',
                    threat INTEGER NOT NULL DEFAULT 0,
                    alive INTEGER NOT NULL DEFAULT 1,
                    data TEXT NOT NULL DEFAULT '{}',
                    PRIMARY KEY (campaign, id)
                );
                CREATE TABLE IF NOT EXISTS dm_edge (
                    campaign TEXT NOT NULL,
                    src TEXT NOT NULL,
                    dst TEXT NOT NULL,
                    relation TEXT NOT NULL,
                    data TEXT NOT NULL DEFAULT '{}',
                    PRIMARY KEY (campaign, src, dst, relation)
                );
                CREATE TABLE IF NOT EXISTS dm_fact (
                    campaign TEXT NOT NULL,
                    id TEXT NOT NULL,
                    kind TEXT NOT NULL DEFAULT '',
                    text TEXT NOT NULL DEFAULT '',
                    PRIMARY KEY (campaign, id)
                );
                CREATE TABLE IF NOT EXISTS dm_fact_known (
                    campaign TEXT NOT NULL,
                    fact TEXT NOT NULL,
                    who TEXT NOT NULL,
                    PRIMARY KEY (campaign, fact, who)
                );
                CREATE TABLE IF NOT EXISTS dm_feature (
                    campaign TEXT NOT NULL,
                    id TEXT NOT NULL,
                    hidden INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY (campaign, id)
                );
                CREATE TABLE IF NOT EXISTS dm_knowledge (
                    campaign TEXT NOT NULL,
                    npc TEXT NOT NULL,
                    ord INTEGER NOT NULL,
                    text TEXT NOT NULL,
                    PRIMARY KEY (campaign, npc, ord)
                );
                CREATE TABLE IF NOT EXISTS dm_event (
                    campaign TEXT NOT NULL,
                    id TEXT NOT NULL,
                    type TEXT NOT NULL DEFAULT '',
                    ts TEXT NOT NULL DEFAULT '',
                    payload TEXT NOT NULL DEFAULT '{}',
                    PRIMARY KEY (campaign, id)
                );
                CREATE TABLE IF NOT EXISTS dm_utterance (
                    campaign TEXT NOT NULL,
                    id TEXT NOT NULL,
                    role TEXT NOT NULL DEFAULT '',
                    who TEXT NOT NULL DEFAULT '',
                    text TEXT NOT NULL DEFAULT '',
                    ts TEXT NOT NULL DEFAULT '',
                    PRIMARY KEY (campaign, id)
                );
                "#,
            )
            .map_err(|err| err.to_string())
    }

    pub fn sync_campaign_json(&mut self, campaign: &Value, force: bool) -> Result<String, String> {
        let cid = campaign
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| "campaign id missing".to_string())?;
        let first = !self.has_campaign(cid)?;
        if force || first {
            self.replace_campaign_json(campaign)?;
            return Ok(self.last_sync_mode.clone());
        }
        match self.sync_incremental(campaign) {
            Ok(()) => {
                self.last_sync_mode = "incremental".into();
                self.incremental_count += 1;
                Ok("incremental".into())
            }
            Err(_) => {
                self.replace_campaign_json(campaign)?;
                Ok(self.last_sync_mode.clone())
            }
        }
    }

    pub fn replace_campaign_json(&mut self, campaign: &Value) -> Result<(), String> {
        let cid = campaign
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| "campaign id missing".to_string())?
            .to_string();
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|err| err.to_string())?;
        wipe_campaign(&tx, &cid)?;
        put_rows(&tx, campaign)?;
        tx.commit().map_err(|err| err.to_string())?;
        self.last_sync_mode = "replace".into();
        self.replace_count += 1;
        Ok(())
    }

    fn sync_incremental(&mut self, campaign: &Value) -> Result<(), String> {
        let cid = campaign
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| "campaign id missing".to_string())?
            .to_string();
        let rows = mirror_rows(campaign);
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|err| err.to_string())?;
        put_rows(&tx, campaign)?;
        delete_missing(&tx, &cid, &rows)?;
        tx.commit().map_err(|err| err.to_string())?;
        Ok(())
    }

    fn has_campaign(&self, campaign_id: &str) -> Result<bool, String> {
        let found: Option<String> = self
            .conn
            .query_row(
                "SELECT campaign FROM dm_meta WHERE campaign=?1",
                [campaign_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| err.to_string())?;
        Ok(found.is_some())
    }

    pub fn record_utterance(&mut self, campaign_id: &str, utterance: &Value) -> Result<(), String> {
        let id = utterance.get("id").and_then(Value::as_str).unwrap_or("");
        if id.is_empty() {
            return Ok(());
        }
        let text = utterance
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(2000)
            .collect::<String>();
        self.conn
            .execute(
                "INSERT INTO dm_utterance (campaign, id, role, who, text, ts)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(campaign, id) DO UPDATE SET
                   role=excluded.role, who=excluded.who, text=excluded.text, ts=excluded.ts",
                params![
                    campaign_id,
                    id,
                    utterance.get("role").and_then(Value::as_str).unwrap_or(""),
                    utterance.get("who").and_then(Value::as_str).unwrap_or(""),
                    text,
                    utterance.get("ts").and_then(Value::as_str).unwrap_or(""),
                ],
            )
            .map_err(|err| err.to_string())?;
        Ok(())
    }

    pub fn entity_ids_by_kind(&self, campaign_id: &str, kind: &str) -> Result<Vec<String>, String> {
        query_strings(
            &self.conn,
            "SELECT id FROM dm_entity WHERE campaign=?1 AND kind=?2",
            params![campaign_id, kind],
        )
    }

    pub fn event_ids(&self, campaign_id: &str, kind: Option<&str>) -> Result<Vec<String>, String> {
        if let Some(kind) = kind {
            query_strings(
                &self.conn,
                "SELECT id FROM dm_event WHERE campaign=?1 AND type=?2",
                params![campaign_id, kind],
            )
        } else {
            query_strings(
                &self.conn,
                "SELECT id FROM dm_event WHERE campaign=?1",
                params![campaign_id],
            )
        }
    }

    pub fn play_event_entity_ids(&self, campaign_id: &str) -> Result<Vec<String>, String> {
        self.entity_ids_by_kind(campaign_id, "event")
    }

    pub fn protocol_event_entity_ids(
        &self,
        campaign_id: &str,
        last_n: usize,
    ) -> Result<Vec<String>, String> {
        let ids = self.play_event_entity_ids(campaign_id)?;
        if last_n == 0 {
            return Ok(Vec::new());
        }
        let start = ids.len().saturating_sub(last_n);
        Ok(ids[start..].to_vec())
    }

    pub fn utterance_ids(&self, campaign_id: &str) -> Result<Vec<String>, String> {
        query_strings(
            &self.conn,
            "SELECT id FROM dm_utterance WHERE campaign=?1 AND id != ''",
            params![campaign_id],
        )
    }

    pub fn utterance_texts(&self, campaign_id: &str) -> Result<Vec<String>, String> {
        query_strings(
            &self.conn,
            "SELECT text FROM dm_utterance WHERE campaign=?1",
            params![campaign_id],
        )
    }

    pub fn quorum_warrant_ids(&self, campaign_id: &str) -> Result<Vec<String>, String> {
        self.entity_ids_by_kind(campaign_id, "warrant")
    }

    pub fn frame_warrant_ids(&self, campaign_id: &str) -> Result<Vec<String>, String> {
        query_strings(
            &self.conn,
            "SELECT e.dst FROM dm_edge e
             JOIN dm_entity n ON n.campaign=e.campaign AND n.id=e.dst
             WHERE e.campaign=?1 AND e.src='__quorum__' AND e.relation='on_frame' AND n.kind='warrant'",
            params![campaign_id],
        )
    }

    pub fn edge_pairs(
        &self,
        campaign_id: &str,
        relation: &str,
    ) -> Result<Vec<(String, String)>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT src, dst FROM dm_edge WHERE campaign=?1 AND relation=?2")
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map(params![campaign_id, relation], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|err| err.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| err.to_string())?);
        }
        Ok(out)
    }

    pub fn evidence(&self, campaign_id: &str, knower: &str) -> Result<Vec<String>, String> {
        let snapshot = self.load_snapshot(campaign_id)?;
        Ok(sorted_ids(walk_evidence(&snapshot, knower)))
    }

    pub fn npc_may_say(&self, campaign_id: &str, npc_id: &str) -> Result<Vec<String>, String> {
        let mut lines = Vec::new();
        let mut stmt = self
            .conn
            .prepare("SELECT text FROM dm_knowledge WHERE campaign=?1 AND npc=?2 ORDER BY ord")
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map(params![campaign_id, npc_id], |row| row.get::<_, String>(0))
            .map_err(|err| err.to_string())?;
        for row in rows {
            let text = row.map_err(|err| err.to_string())?.trim().to_string();
            if !text.is_empty() && !lines.contains(&text) {
                lines.push(text);
            }
        }
        let reached: HashSet<String> = self.evidence(campaign_id, npc_id)?.into_iter().collect();
        let mut facts = self
            .conn
            .prepare("SELECT id, text FROM dm_fact WHERE campaign=?1")
            .map_err(|err| err.to_string())?;
        let fact_rows = facts
            .query_map([campaign_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|err| err.to_string())?;
        for row in fact_rows {
            let (id, text) = row.map_err(|err| err.to_string())?;
            let text = text.trim().to_string();
            if reached.contains(&id) && !text.is_empty() && !lines.contains(&text) {
                lines.push(text);
            }
        }
        Ok(lines)
    }

    pub fn backup_to(&self, dest_path: &str) -> Result<bool, String> {
        let mut dest = Connection::open(dest_path).map_err(|err| err.to_string())?;
        let backup =
            rusqlite::backup::Backup::new(&self.conn, &mut dest).map_err(|err| err.to_string())?;
        backup
            .run_to_completion(5, Duration::from_millis(50), None)
            .map_err(|err| err.to_string())?;
        Ok(true)
    }

    fn load_snapshot(&self, campaign_id: &str) -> Result<MirrorSnapshot, String> {
        let location: String = self
            .conn
            .query_row(
                "SELECT current_location FROM dm_meta WHERE campaign=?1",
                [campaign_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| err.to_string())?
            .unwrap_or_default();
        let mut entities = HashMap::new();
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, kind, name, loc, threat, alive, data FROM dm_entity WHERE campaign=?1",
            )
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map([campaign_id], |row| {
                Ok(MirrorEntity {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    loc: row.get(3)?,
                    threat: row.get::<_, i64>(4)? != 0,
                    alive: row.get::<_, i64>(5)? != 0,
                    data: serde_json::from_str(&row.get::<_, String>(6)?).unwrap_or(json!({})),
                })
            })
            .map_err(|err| err.to_string())?;
        for row in rows {
            let entity = row.map_err(|err| err.to_string())?;
            entities.insert(entity.id.clone(), entity);
        }
        let mut edges = Vec::new();
        let mut edge_stmt = self
            .conn
            .prepare("SELECT src, dst, relation FROM dm_edge WHERE campaign=?1")
            .map_err(|err| err.to_string())?;
        let edge_rows = edge_stmt
            .query_map([campaign_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|err| err.to_string())?;
        for row in edge_rows {
            edges.push(row.map_err(|err| err.to_string())?);
        }
        let mut known = HashMap::<String, HashSet<String>>::new();
        let mut known_stmt = self
            .conn
            .prepare("SELECT fact, who FROM dm_fact_known WHERE campaign=?1")
            .map_err(|err| err.to_string())?;
        let known_rows = known_stmt
            .query_map([campaign_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|err| err.to_string())?;
        for row in known_rows {
            let (fact, who) = row.map_err(|err| err.to_string())?;
            known.entry(fact).or_default().insert(who);
        }
        let mut hidden = HashMap::new();
        let mut feature_stmt = self
            .conn
            .prepare("SELECT id, hidden FROM dm_feature WHERE campaign=?1")
            .map_err(|err| err.to_string())?;
        let feature_rows = feature_stmt
            .query_map([campaign_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? != 0))
            })
            .map_err(|err| err.to_string())?;
        for row in feature_rows {
            let (id, is_hidden) = row.map_err(|err| err.to_string())?;
            hidden.insert(id, is_hidden);
        }
        Ok(MirrorSnapshot {
            location,
            entities,
            edges,
            known,
            hidden,
        })
    }
}

impl GraphMirror for SqliteGraphMirror {
    fn sync_campaign(
        &mut self,
        campaign: &CampaignRecord,
        entities: &[EntityRecord],
    ) -> Result<(), String> {
        let mut entity_map = serde_json::Map::new();
        for entity in entities {
            entity_map.insert(
                entity.id.clone(),
                json!({
                    "id": entity.id,
                    "kind": entity.kind,
                    "name": entity.name,
                    "data": entity.data,
                }),
            );
        }
        let payload = json!({
            "id": campaign.id,
            "current_location": campaign.current_location.clone().unwrap_or_default(),
            "entities": entity_map,
            "edges": [],
            "facts": [],
            "event_log": [],
            "utterances": [],
        });
        self.sync_campaign_json(&payload, false)?;
        Ok(())
    }
}

struct MirrorRows {
    entities: HashSet<String>,
    features: HashSet<String>,
    knowledge: HashSet<(String, i64)>,
    edges: HashSet<(String, String, String)>,
    facts: HashSet<String>,
    known: HashSet<(String, String)>,
    events: HashSet<String>,
    utterances: HashSet<String>,
}

struct MirrorEntity {
    id: String,
    kind: String,
    loc: String,
    threat: bool,
    alive: bool,
    data: Value,
}

struct MirrorSnapshot {
    location: String,
    entities: HashMap<String, MirrorEntity>,
    edges: Vec<(String, String, String)>,
    known: HashMap<String, HashSet<String>>,
    hidden: HashMap<String, bool>,
}

fn query_strings(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<String>, String> {
    let mut stmt = conn.prepare(sql).map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map(params, |row| row.get::<_, String>(0))
        .map_err(|err| err.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|err| err.to_string())?);
    }
    Ok(out)
}

fn wipe_campaign(tx: &rusqlite::Transaction<'_>, campaign_id: &str) -> Result<(), String> {
    for table in [
        "dm_meta",
        "dm_entity",
        "dm_edge",
        "dm_fact",
        "dm_fact_known",
        "dm_feature",
        "dm_knowledge",
        "dm_event",
        "dm_utterance",
    ] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE campaign=?1"),
            [campaign_id],
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(())
}

fn put_rows(tx: &rusqlite::Transaction<'_>, campaign: &Value) -> Result<(), String> {
    let cid = campaign.get("id").and_then(Value::as_str).unwrap_or("");
    let loc = campaign
        .get("current_location")
        .and_then(Value::as_str)
        .unwrap_or("");
    tx.execute(
        "INSERT INTO dm_meta (campaign, current_location) VALUES (?1, ?2)
         ON CONFLICT(campaign) DO UPDATE SET current_location=excluded.current_location",
        params![cid, loc],
    )
    .map_err(|err| err.to_string())?;

    if let Some(entities) = campaign.get("entities").and_then(Value::as_object) {
        for (id, entity) in entities {
            let kind = entity.get("kind").and_then(Value::as_str).unwrap_or("");
            let name = entity.get("name").and_then(Value::as_str).unwrap_or("");
            let data = entity.get("data").cloned().unwrap_or(json!({}));
            let eloc = if kind == "pc" {
                loc.to_string()
            } else {
                data.get("location")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            let threat = if kind == "pc" {
                data.get("scenes")
                    .and_then(|scenes| scenes.get(loc))
                    .and_then(|scene| scene.get("threat"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            } else {
                false
            };
            tx.execute(
                "INSERT INTO dm_entity (campaign, id, kind, name, loc, threat, alive, data)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(campaign, id) DO UPDATE SET
                   kind=excluded.kind, name=excluded.name, loc=excluded.loc,
                   threat=excluded.threat, alive=excluded.alive, data=excluded.data",
                params![
                    cid,
                    id,
                    kind,
                    name,
                    eloc,
                    threat as i64,
                    entity_alive(entity) as i64,
                    data.to_string()
                ],
            )
            .map_err(|err| err.to_string())?;
            if kind == "feature" {
                let hidden = data.get("hidden").and_then(Value::as_bool).unwrap_or(false);
                tx.execute(
                    "INSERT INTO dm_feature (campaign, id, hidden) VALUES (?1, ?2, ?3)
                     ON CONFLICT(campaign, id) DO UPDATE SET hidden=excluded.hidden",
                    params![cid, id, hidden as i64],
                )
                .map_err(|err| err.to_string())?;
            }
            if kind == "npc" {
                if let Some(lines) = data.get("knowledge").and_then(Value::as_array) {
                    for (ord, line) in lines.iter().enumerate() {
                        let text = line.as_str().unwrap_or("").trim();
                        if text.is_empty() {
                            continue;
                        }
                        tx.execute(
                            "INSERT INTO dm_knowledge (campaign, npc, ord, text)
                             VALUES (?1, ?2, ?3, ?4)
                             ON CONFLICT(campaign, npc, ord) DO UPDATE SET text=excluded.text",
                            params![cid, id, ord as i64, text],
                        )
                        .map_err(|err| err.to_string())?;
                    }
                }
            }
        }
    }

    if let Some(edges) = campaign.get("edges").and_then(Value::as_array) {
        for edge in edges {
            tx.execute(
                "INSERT INTO dm_edge (campaign, src, dst, relation, data)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(campaign, src, dst, relation) DO UPDATE SET data=excluded.data",
                params![
                    cid,
                    edge.get("src").and_then(Value::as_str).unwrap_or(""),
                    edge.get("dst").and_then(Value::as_str).unwrap_or(""),
                    edge.get("relation").and_then(Value::as_str).unwrap_or(""),
                    edge.get("data").cloned().unwrap_or(json!({})).to_string()
                ],
            )
            .map_err(|err| err.to_string())?;
        }
    }

    if let Some(facts) = campaign.get("facts").and_then(Value::as_array) {
        for fact in facts {
            let id = fact.get("id").and_then(Value::as_str).unwrap_or("");
            tx.execute(
                "INSERT INTO dm_fact (campaign, id, kind, text) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(campaign, id) DO UPDATE SET kind=excluded.kind, text=excluded.text",
                params![
                    cid,
                    id,
                    fact.get("kind").and_then(Value::as_str).unwrap_or(""),
                    fact.get("text").and_then(Value::as_str).unwrap_or("")
                ],
            )
            .map_err(|err| err.to_string())?;
            if let Some(known) = fact.get("known_by").and_then(Value::as_array) {
                for who in known {
                    let who = who.as_str().unwrap_or("");
                    tx.execute(
                        "INSERT OR IGNORE INTO dm_fact_known (campaign, fact, who) VALUES (?1, ?2, ?3)",
                        params![cid, id, who],
                    )
                    .map_err(|err| err.to_string())?;
                }
            }
        }
    }

    let events = campaign
        .get("event_log")
        .or_else(|| campaign.get("events"))
        .and_then(Value::as_array);
    if let Some(events) = events {
        for event in events {
            let id = event.get("id").and_then(Value::as_str).unwrap_or("");
            if id.is_empty() {
                continue;
            }
            tx.execute(
                "INSERT INTO dm_event (campaign, id, type, ts, payload) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(campaign, id) DO UPDATE SET
                   type=excluded.type, ts=excluded.ts, payload=excluded.payload",
                params![
                    cid,
                    id,
                    event.get("type").and_then(Value::as_str).unwrap_or(""),
                    event.get("ts").and_then(Value::as_str).unwrap_or(""),
                    event
                        .get("payload")
                        .cloned()
                        .unwrap_or(json!({}))
                        .to_string()
                ],
            )
            .map_err(|err| err.to_string())?;
        }
    }

    if let Some(utterances) = campaign.get("utterances").and_then(Value::as_array) {
        for utterance in utterances {
            let id = utterance.get("id").and_then(Value::as_str).unwrap_or("");
            if id.is_empty() {
                continue;
            }
            let text = utterance
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .chars()
                .take(2000)
                .collect::<String>();
            tx.execute(
                "INSERT INTO dm_utterance (campaign, id, role, who, text, ts)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(campaign, id) DO UPDATE SET
                   role=excluded.role, who=excluded.who, text=excluded.text, ts=excluded.ts",
                params![
                    cid,
                    id,
                    utterance.get("role").and_then(Value::as_str).unwrap_or(""),
                    utterance.get("who").and_then(Value::as_str).unwrap_or(""),
                    text,
                    utterance.get("ts").and_then(Value::as_str).unwrap_or("")
                ],
            )
            .map_err(|err| err.to_string())?;
        }
    }
    Ok(())
}

fn mirror_rows(campaign: &Value) -> MirrorRows {
    let mut rows = MirrorRows {
        entities: HashSet::new(),
        features: HashSet::new(),
        knowledge: HashSet::new(),
        edges: HashSet::new(),
        facts: HashSet::new(),
        known: HashSet::new(),
        events: HashSet::new(),
        utterances: HashSet::new(),
    };
    if let Some(entities) = campaign.get("entities").and_then(Value::as_object) {
        for (id, entity) in entities {
            rows.entities.insert(id.clone());
            let kind = entity.get("kind").and_then(Value::as_str).unwrap_or("");
            if kind == "feature" {
                rows.features.insert(id.clone());
            }
            if kind == "npc" {
                if let Some(lines) = entity
                    .get("data")
                    .and_then(|data| data.get("knowledge"))
                    .and_then(Value::as_array)
                {
                    for (ord, line) in lines.iter().enumerate() {
                        if !line.as_str().unwrap_or("").trim().is_empty() {
                            rows.knowledge.insert((id.clone(), ord as i64));
                        }
                    }
                }
            }
        }
    }
    if let Some(edges) = campaign.get("edges").and_then(Value::as_array) {
        for edge in edges {
            rows.edges.insert((
                edge.get("src").and_then(Value::as_str).unwrap_or("").into(),
                edge.get("dst").and_then(Value::as_str).unwrap_or("").into(),
                edge.get("relation")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
            ));
        }
    }
    if let Some(facts) = campaign.get("facts").and_then(Value::as_array) {
        for fact in facts {
            let id = fact
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            rows.facts.insert(id.clone());
            if let Some(known) = fact.get("known_by").and_then(Value::as_array) {
                for who in known {
                    rows.known
                        .insert((id.clone(), who.as_str().unwrap_or("").into()));
                }
            }
        }
    }
    let events = campaign
        .get("event_log")
        .or_else(|| campaign.get("events"))
        .and_then(Value::as_array);
    if let Some(events) = events {
        for event in events {
            let id = event.get("id").and_then(Value::as_str).unwrap_or("");
            if !id.is_empty() {
                rows.events.insert(id.into());
            }
        }
    }
    if let Some(utterances) = campaign.get("utterances").and_then(Value::as_array) {
        for utterance in utterances {
            let id = utterance.get("id").and_then(Value::as_str).unwrap_or("");
            if !id.is_empty() {
                rows.utterances.insert(id.into());
            }
        }
    }
    rows
}

fn delete_missing(
    tx: &rusqlite::Transaction<'_>,
    campaign_id: &str,
    want: &MirrorRows,
) -> Result<(), String> {
    delete_absent_ids(tx, "dm_entity", campaign_id, &want.entities)?;
    delete_absent_ids(tx, "dm_feature", campaign_id, &want.features)?;
    delete_absent_ids(tx, "dm_fact", campaign_id, &want.facts)?;
    delete_absent_ids(tx, "dm_event", campaign_id, &want.events)?;
    delete_absent_ids(tx, "dm_utterance", campaign_id, &want.utterances)?;

    let mut knowledge = tx
        .prepare("SELECT npc, ord FROM dm_knowledge WHERE campaign=?1")
        .map_err(|err| err.to_string())?;
    let have_knowledge: Vec<(String, i64)> = knowledge
        .query_map([campaign_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|err| err.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|err| err.to_string())?;
    drop(knowledge);
    for (npc, ord) in have_knowledge {
        if !want.knowledge.contains(&(npc.clone(), ord)) {
            tx.execute(
                "DELETE FROM dm_knowledge WHERE campaign=?1 AND npc=?2 AND ord=?3",
                params![campaign_id, npc, ord],
            )
            .map_err(|err| err.to_string())?;
        }
    }

    let mut edges = tx
        .prepare("SELECT src, dst, relation FROM dm_edge WHERE campaign=?1")
        .map_err(|err| err.to_string())?;
    let have_edges: Vec<(String, String, String)> = edges
        .query_map([campaign_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .map_err(|err| err.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|err| err.to_string())?;
    drop(edges);
    for (src, dst, relation) in have_edges {
        if !want
            .edges
            .contains(&(src.clone(), dst.clone(), relation.clone()))
        {
            tx.execute(
                "DELETE FROM dm_edge WHERE campaign=?1 AND src=?2 AND dst=?3 AND relation=?4",
                params![campaign_id, src, dst, relation],
            )
            .map_err(|err| err.to_string())?;
        }
    }

    let mut known = tx
        .prepare("SELECT fact, who FROM dm_fact_known WHERE campaign=?1")
        .map_err(|err| err.to_string())?;
    let have_known: Vec<(String, String)> = known
        .query_map([campaign_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|err| err.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|err| err.to_string())?;
    drop(known);
    for (fact, who) in have_known {
        if !want.known.contains(&(fact.clone(), who.clone())) {
            tx.execute(
                "DELETE FROM dm_fact_known WHERE campaign=?1 AND fact=?2 AND who=?3",
                params![campaign_id, fact, who],
            )
            .map_err(|err| err.to_string())?;
        }
    }
    Ok(())
}

fn delete_absent_ids(
    tx: &rusqlite::Transaction<'_>,
    table: &str,
    campaign_id: &str,
    want: &HashSet<String>,
) -> Result<(), String> {
    let mut stmt = tx
        .prepare(&format!("SELECT id FROM {table} WHERE campaign=?1"))
        .map_err(|err| err.to_string())?;
    let have: Vec<String> = stmt
        .query_map([campaign_id], |row| row.get(0))
        .map_err(|err| err.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|err| err.to_string())?;
    drop(stmt);
    for id in have {
        if !want.contains(&id) {
            tx.execute(
                &format!("DELETE FROM {table} WHERE campaign=?1 AND id=?2"),
                params![campaign_id, id],
            )
            .map_err(|err| err.to_string())?;
        }
    }
    Ok(())
}

fn entity_alive(entity: &Value) -> bool {
    let data = entity.get("data").cloned().unwrap_or(json!({}));
    if let Some(conditions) = data.get("conditions").and_then(Value::as_array) {
        if conditions.iter().any(|item| item.as_str() == Some("dead")) {
            return false;
        }
    }
    match data.get("hp") {
        Some(Value::Number(hp)) => hp.as_f64().unwrap_or(1.0) > 0.0,
        Some(Value::Null) | None => true,
        _ => true,
    }
}

fn feature_id(location: &str, local: &str) -> String {
    format!("{location}#{local}")
}

/// Walk evidence on a committed campaign document. The optional mirror is not read.
pub fn evidence_of_campaign(campaign: &Value, knower: &str) -> Vec<String> {
    sorted_ids(walk_evidence(&snapshot_from_campaign(campaign), knower))
}

fn sorted_ids(reached: HashSet<String>) -> Vec<String> {
    let mut ids: Vec<String> = reached.into_iter().collect();
    ids.sort();
    ids
}

fn snapshot_from_campaign(campaign: &Value) -> MirrorSnapshot {
    let location = campaign
        .get("current_location")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut entities = HashMap::new();
    let mut hidden = HashMap::new();
    if let Some(rows) = campaign.get("entities").and_then(Value::as_object) {
        for (id, entity) in rows {
            let kind = entity
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let data = entity.get("data").cloned().unwrap_or(json!({}));
            let loc = if kind == "pc" {
                location.clone()
            } else {
                data.get("location")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            let threat = if kind == "pc" {
                data.get("scenes")
                    .and_then(|scenes| scenes.get(&location))
                    .and_then(|scene| scene.get("threat"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            } else {
                false
            };
            if kind == "feature" {
                hidden.insert(
                    id.clone(),
                    data.get("hidden").and_then(Value::as_bool).unwrap_or(false),
                );
            }
            entities.insert(
                id.clone(),
                MirrorEntity {
                    id: id.clone(),
                    kind,
                    loc,
                    threat,
                    alive: entity_alive(entity),
                    data,
                },
            );
        }
    }
    let mut edges = Vec::new();
    if let Some(rows) = campaign.get("edges").and_then(Value::as_array) {
        for edge in rows {
            edges.push((
                edge.get("src")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                edge.get("dst")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                edge.get("relation")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            ));
        }
    }
    let mut known = HashMap::<String, HashSet<String>>::new();
    if let Some(rows) = campaign.get("facts").and_then(Value::as_array) {
        for fact in rows {
            let id = fact.get("id").and_then(Value::as_str).unwrap_or("");
            if id.is_empty() {
                continue;
            }
            if let Some(who) = fact.get("known_by").and_then(Value::as_array) {
                for knower in who {
                    if let Some(knower) = knower.as_str() {
                        known
                            .entry(id.to_string())
                            .or_default()
                            .insert(knower.to_string());
                    }
                }
            }
        }
    }
    MirrorSnapshot {
        location,
        entities,
        edges,
        known,
        hidden,
    }
}

fn walk_evidence(snapshot: &MirrorSnapshot, knower: &str) -> HashSet<String> {
    let mut reached = HashSet::new();
    reached.insert(knower.to_string());
    let ent = snapshot.entities.get(knower);
    let loc = ent.map(|entity| {
        if entity.kind == "pc" {
            snapshot.location.clone()
        } else {
            entity.loc.clone()
        }
    });
    if let Some(loc) = loc.as_ref().filter(|value| !value.is_empty()) {
        reached.insert(loc.clone());
    }
    for (fact, who) in &snapshot.known {
        if who.contains(knower) {
            reached.insert(fact.clone());
        }
    }
    for (src, dst, relation) in &snapshot.edges {
        if src == knower && relation == "knows" {
            reached.insert(dst.clone());
        }
    }
    if let Some(entity) = ent {
        if entity.kind == "pc" {
            let loc_key = loc.clone().unwrap_or_default();
            if let Some(scene) = entity
                .data
                .get("scenes")
                .and_then(|scenes| scenes.get(&loc_key))
            {
                if let Some(features) = scene.get("features").and_then(Value::as_array) {
                    for fid in features {
                        if let Some(fid) = fid.as_str() {
                            reached.insert(feature_id(&loc_key, fid));
                        }
                    }
                }
                if let Some(revealed) = scene.get("revealed").and_then(Value::as_array) {
                    for iid in revealed {
                        if let Some(iid) = iid.as_str() {
                            reached.insert(iid.to_string());
                        }
                    }
                }
            }
            if let Some(places) = entity.data.get("known_places").and_then(Value::as_array) {
                for pid in places {
                    if let Some(pid) = pid.as_str() {
                        reached.insert(pid.to_string());
                    }
                }
            }
            if let Some(inventory) = entity.data.get("inventory").and_then(Value::as_array) {
                for item in inventory {
                    if let Some(iid) = item.as_str() {
                        reached.insert(iid.to_string());
                    } else if let Some(iid) = item.get("id").and_then(Value::as_str) {
                        reached.insert(iid.to_string());
                    }
                }
            }
        }
    }
    let Some(loc) = loc.filter(|value| !value.is_empty()) else {
        return reached;
    };
    for (src, dst, relation) in &snapshot.edges {
        if src != &loc || relation != "has_feature" {
            continue;
        }
        let hidden = snapshot.hidden.get(dst).copied().unwrap_or_else(|| {
            snapshot
                .entities
                .get(dst)
                .and_then(|feat| feat.data.get("hidden").and_then(Value::as_bool))
                .unwrap_or(false)
        });
        if reached.contains(dst) || !hidden {
            reached.insert(dst.clone());
        }
    }
    let pcs_here = snapshot.location == loc;
    for other in snapshot.entities.values() {
        if reached.contains(&other.id) {
            continue;
        }
        if (other.kind == "npc" && other.loc == loc) || (other.kind == "pc" && pcs_here) {
            reached.insert(other.id.clone());
        }
    }
    let mut threat_here = false;
    if pcs_here {
        for witness in snapshot.entities.values() {
            if witness.kind != "pc" {
                continue;
            }
            let scene = witness
                .data
                .get("scenes")
                .and_then(|scenes| scenes.get(&loc));
            if witness.threat
                || scene
                    .and_then(|row| row.get("threat"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            {
                threat_here = true;
            }
            if ent.map(|row| row.kind.as_str()) == Some("pc") {
                continue;
            }
            if let Some(scene) = scene {
                if let Some(revealed) = scene.get("revealed").and_then(Value::as_array) {
                    for iid in revealed {
                        if let Some(iid) = iid.as_str() {
                            reached.insert(iid.to_string());
                        }
                    }
                }
                if let Some(features) = scene.get("features").and_then(Value::as_array) {
                    for fid in features {
                        if let Some(fid) = fid.as_str() {
                            reached.insert(feature_id(&loc, fid));
                        }
                    }
                }
            }
        }
    }
    if threat_here {
        for other in snapshot.entities.values() {
            if other.kind == "enemy" && other.alive && other.loc == loc {
                reached.insert(other.id.clone());
            }
        }
    }
    let holders = reached.clone();
    for (src, dst, relation) in &snapshot.edges {
        if relation == "holds" && holders.contains(src) {
            reached.insert(dst.clone());
        }
    }
    reached
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn campaign(include_ally: bool) -> Value {
        let mut entities = json!({
            "pc": {"id": "pc", "kind": "pc", "name": "Ada", "data": {"hp": 10, "location": "hall"}},
            "guide": {"id": "guide", "kind": "npc", "name": "Bo", "data": {"location": "hall", "knowledge": ["The fog is not natural"]}},
        });
        if include_ally {
            entities["ally"] =
                json!({"id": "ally", "kind": "npc", "name": "Cy", "data": {"location": "hall"}});
        }
        json!({
            "id": "played",
            "current_location": "hall",
            "entities": entities,
            "edges": [{"src": "pc", "dst": "secret", "relation": "knows", "data": {}}],
            "facts": [{"id": "secret", "kind": "gm_secret", "text": "Private map", "known_by": ["pc"]}],
            "event_log": [{"id": "ev1", "type": "quorum_move", "ts": "2026-12-21T00:00:00Z", "payload": {}}],
            "utterances": [{"id": "u1", "role": "player", "who": "pc", "text": "Hello", "ts": "2026-12-21T00:00:00Z"}],
        })
    }

    #[test]
    fn production_mirror_syncs_knowledge_and_drops_removed_rows() {
        let mut mirror = SqliteGraphMirror::open(":memory:").unwrap();
        assert_eq!(
            mirror.sync_campaign_json(&campaign(true), false).unwrap(),
            "replace"
        );
        assert!(mirror
            .entity_ids_by_kind("played", "npc")
            .unwrap()
            .contains(&"ally".into()));
        assert_eq!(
            mirror.npc_may_say("played", "guide").unwrap(),
            vec!["The fog is not natural".to_string()]
        );
        assert_eq!(
            mirror.sync_campaign_json(&campaign(false), false).unwrap(),
            "incremental"
        );
        let npcs = mirror.entity_ids_by_kind("played", "npc").unwrap();
        assert!(!npcs.contains(&"ally".into()));
        assert!(npcs.contains(&"guide".into()));
        let reached = mirror.evidence("played", "pc").unwrap();
        assert!(reached.contains(&"secret".into()));
        assert!(mirror
            .event_ids("played", Some("quorum_move"))
            .unwrap()
            .contains(&"ev1".into()));
        assert!(mirror
            .utterance_ids("played")
            .unwrap()
            .contains(&"u1".into()));
    }

    #[test]
    fn committed_campaign_evidence_does_not_need_the_mirror() {
        let reached = evidence_of_campaign(&campaign(true), "pc");
        assert!(reached.contains(&"secret".into()));
        assert!(reached.contains(&"hall".into()));
        assert!(reached.contains(&"guide".into()));
        assert!(reached.contains(&"ally".into()));
        let without_ally = evidence_of_campaign(&campaign(false), "pc");
        assert!(!without_ally.contains(&"ally".into()));
        assert!(without_ally.contains(&"secret".into()));
    }

    #[test]
    fn close_releases_the_sidecar_and_keeps_the_committed_sync() {
        let mut path = std::env::temp_dir();
        path.push(format!("enedi-mirror-close-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut mirror = SqliteGraphMirror::open(path.to_str().unwrap()).unwrap();
        mirror.replace_campaign_json(&campaign(true)).unwrap();
        if let Err(failed) = mirror.close() {
            panic!("close releases the sidecar: {}", failed.1);
        }
        let reopened = SqliteGraphMirror::open(path.to_str().unwrap()).unwrap();
        assert!(reopened
            .entity_ids_by_kind("played", "npc")
            .unwrap()
            .contains(&"ally".into()));
        if let Err(failed) = reopened.close() {
            panic!("close releases the reopened sidecar: {}", failed.1);
        }
        let _ = std::fs::remove_file(&path);
    }
}
