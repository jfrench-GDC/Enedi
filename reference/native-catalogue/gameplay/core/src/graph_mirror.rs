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

/// Prompt lines for what this knower's walk already reaches. An unreached
/// node contributes a count and no name.
pub fn describe_pack(campaign: &Value, knower: &str) -> Vec<String> {
    let reached: HashSet<String> = evidence_of_campaign(campaign, knower).into_iter().collect();
    let mut lines = vec!["Evidence (name only what this walk reaches):".into()];
    let loc_id = campaign
        .get("current_location")
        .and_then(Value::as_str)
        .unwrap_or("");
    let entities = campaign.get("entities").and_then(Value::as_object);
    let loc = entities.and_then(|rows| rows.get(loc_id));
    if let Some(loc) = loc.filter(|_| reached.contains(loc_id)) {
        let name = loc.get("name").and_then(Value::as_str).unwrap_or(loc_id);
        let desc = loc
            .pointer("/data/description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if desc.is_empty() {
            lines.push(format!("Place: {name}."));
        } else {
            lines.push(format!("Place: {name}. {desc}"));
        }
    }
    let edges = campaign
        .get("edges")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut feats = Vec::new();
    let mut hidden = 0;
    if !loc_id.is_empty() {
        for edge in &edges {
            if edge.get("src").and_then(Value::as_str) != Some(loc_id)
                || edge.get("relation").and_then(Value::as_str) != Some("has_feature")
            {
                continue;
            }
            let Some(dst) = edge.get("dst").and_then(Value::as_str) else {
                continue;
            };
            let Some(feat) = entities.and_then(|rows| rows.get(dst)) else {
                continue;
            };
            if reached.contains(dst) {
                feats.push(feat);
            } else {
                hidden += 1;
            }
        }
    }
    if !feats.is_empty() {
        lines.push("Places in sight:".into());
        for feat in feats {
            let name = feat.get("name").and_then(Value::as_str).unwrap_or("");
            let local = feat
                .pointer("/data/local_id")
                .and_then(Value::as_str)
                .or_else(|| feat.get("id").and_then(Value::as_str))
                .unwrap_or("");
            let text = feat
                .pointer("/data/text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if text.is_empty() {
                lines.push(format!("  - {local} ({name})"));
            } else {
                lines.push(format!("  - {local} ({name}): {text}"));
            }
        }
    }
    if hidden > 0 {
        lines.push(format!(
            "{hidden} places here are still unseen. Do not name them or what they hide."
        ));
    }
    let mut found = Vec::new();
    let mut carried = Vec::new();
    let mut shut = 0;
    for edge in &edges {
        let relation = edge.get("relation").and_then(Value::as_str).unwrap_or("");
        let src = edge.get("src").and_then(Value::as_str).unwrap_or("");
        let dst = edge.get("dst").and_then(Value::as_str).unwrap_or("");
        if relation == "located_at" && dst == loc_id {
            let Some(obj) = entities.and_then(|rows| rows.get(src)) else {
                continue;
            };
            if reached.contains(src) {
                found.push(obj);
            } else {
                shut += 1;
            }
        } else if relation == "holds" && reached.contains(src) && reached.contains(dst) {
            if let Some(obj) = entities.and_then(|rows| rows.get(dst)) {
                if obj.get("kind").and_then(Value::as_str) == Some("object") {
                    carried.push(obj);
                }
            }
        }
    }
    if !found.is_empty() {
        lines.push("Things already found:".into());
        for obj in &found {
            let id = obj.get("id").and_then(Value::as_str).unwrap_or("");
            let name = obj.get("name").and_then(Value::as_str).unwrap_or(id);
            lines.push(format!("  - {id} ({name})"));
        }
    }
    if !carried.is_empty() {
        lines.push("Carried where it can be seen:".into());
        let mut seen: HashSet<String> = found
            .iter()
            .filter_map(|obj| obj.get("id").and_then(Value::as_str).map(str::to_string))
            .collect();
        for obj in carried {
            let id = obj.get("id").and_then(Value::as_str).unwrap_or("");
            if !seen.insert(id.to_string()) {
                continue;
            }
            let holder = edges.iter().find_map(|edge| {
                (edge.get("dst").and_then(Value::as_str) == Some(id)
                    && edge.get("relation").and_then(Value::as_str) == Some("holds"))
                .then(|| edge.get("src").and_then(Value::as_str).unwrap_or(""))
            });
            let who = holder.and_then(|holder| entities.and_then(|rows| rows.get(holder)));
            let on = match who {
                Some(who) if who.get("id").and_then(Value::as_str) != Some(knower) => {
                    format!(
                        " — on {}",
                        who.get("name").and_then(Value::as_str).unwrap_or("")
                    )
                }
                _ => String::new(),
            };
            let name = obj.get("name").and_then(Value::as_str).unwrap_or(id);
            lines.push(format!("  - {id} ({name}){on}"));
        }
    }
    if shut > 0 {
        lines.push(format!(
            "{shut} things here are still shut or unnoticed. Do not name them."
        ));
    }
    let learned: Vec<&str> = campaign
        .get("facts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|fact| {
            fact.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| reached.contains(id))
        })
        .filter_map(|fact| fact.get("text").and_then(Value::as_str).map(str::trim))
        .filter(|text| !text.is_empty())
        .collect();
    if !learned.is_empty() {
        lines.push("Facts this person has learned:".into());
        for text in learned {
            lines.push(format!("  - {text}"));
        }
    }
    lines
}

/// Campaign-document lines the GM can read without asking the engine.
pub fn context_tail(campaign: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(objectives) = campaign.get("objectives").and_then(Value::as_object) {
        if !objectives.is_empty() {
            lines.push("Objectives:".into());
            for (name, meta) in objectives {
                let status = meta.get("status").and_then(Value::as_str).unwrap_or("open");
                let description = meta
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                lines.push(format!("  - {name}: {status} — {description}"));
            }
        }
    }
    let events = campaign
        .get("event_log")
        .or_else(|| campaign.get("events"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let gates: Vec<&Value> = events
        .iter()
        .filter(|event| {
            event.get("type").and_then(Value::as_str) == Some("ability_used")
                && event.pointer("/payload/gate").is_some()
        })
        .collect();
    if !gates.is_empty() {
        lines.push("Recent gate outcomes (why the DC shifted):".into());
        for event in gates.iter().rev().take(3).rev() {
            let payload = event.get("payload").cloned().unwrap_or(json!({}));
            let gate = payload.get("gate").cloned().unwrap_or(json!({}));
            lines.push(format!(
                "  - {}.{}: {} +{} = {} vs DC {} -> {} (base {}, env {:+}, target {:+})",
                payload.get("item").and_then(Value::as_str).unwrap_or(""),
                payload.get("ability").and_then(Value::as_str).unwrap_or(""),
                gate_face(&gate),
                gate.get("proficiency")
                    .map(json_display)
                    .unwrap_or_default(),
                gate.get("total").map(json_display).unwrap_or_default(),
                gate.get("effective_dc")
                    .map(json_display)
                    .unwrap_or_default(),
                gate.get("outcome").and_then(Value::as_str).unwrap_or(""),
                gate.get("base_dc").map(json_display).unwrap_or_default(),
                gate.get("env_mod").and_then(Value::as_i64).unwrap_or(0),
                gate.get("target_mod").and_then(Value::as_i64).unwrap_or(0),
            ));
        }
    }
    let rolls = campaign
        .get("roll_log")
        .or_else(|| campaign.get("rolls"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !rolls.is_empty() {
        lines.push("Recent rolls:".into());
        let start = rolls.len().saturating_sub(6);
        for roll in &rolls[start..] {
            let purpose = roll.get("purpose").and_then(Value::as_str).unwrap_or("");
            let formula = roll.get("formula").and_then(Value::as_str).unwrap_or("");
            let total = roll.get("total").map(json_display).unwrap_or_default();
            let outcome = roll
                .get("outcome")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(|text| format!(" ({text})"))
                .unwrap_or_default();
            lines.push(format!("  - {purpose}: {formula} = {total}{outcome}"));
        }
    }
    if !events.is_empty() {
        let start = events.len().saturating_sub(6);
        let types: Vec<&str> = events[start..]
            .iter()
            .filter_map(|event| event.get("type").and_then(Value::as_str))
            .collect();
        lines.push(format!("Recent events: {}", types.join(", ")));
    }
    lines
}

/// Document-backed GM context sections. Engine queries stay with the host.
pub fn context_scene(campaign: &Value, scenario: &Value) -> Value {
    let title = scenario
        .get("title")
        .and_then(Value::as_str)
        .or_else(|| campaign.get("scenario_id").and_then(Value::as_str))
        .unwrap_or("");
    let ruleset = scenario
        .get("ruleset")
        .and_then(Value::as_str)
        .or_else(|| campaign.get("ruleset").and_then(Value::as_str))
        .unwrap_or("");
    let description = scenario
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("");
    let head = vec![format!("# {title} — {ruleset}"), description.to_string()];
    let pc = first_pc(campaign);
    let mut pc_lines = Vec::new();
    if let Some(pc) = pc {
        let name = entity_name(pc);
        if !name.is_empty() {
            pc_lines.push(format!(
                "The player character is {name}. That name is for the sheet. Narrate them in the second person, as you. Never use their name in the narration, and never call them pc."
            ));
        }
        if let Some(background) = pc
            .pointer("/data/background")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
        {
            pc_lines.push(format!("Who they are: {background}"));
        }
    }
    let loc_id = campaign
        .get("current_location")
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut place = Vec::new();
    let authored = scenario
        .get("locations")
        .and_then(Value::as_object)
        .and_then(|rows| rows.get(loc_id));
    let live = entity_of(campaign, loc_id);
    if authored.is_some() || live.is_some() {
        let name = authored
            .and_then(|row| row.get("name").and_then(Value::as_str))
            .or_else(|| live.map(entity_name))
            .unwrap_or("");
        let description = authored
            .and_then(|row| row.get("description").and_then(Value::as_str))
            .or_else(|| {
                live.and_then(|row| row.pointer("/data/description").and_then(Value::as_str))
            })
            .unwrap_or("");
        place.push(format!("Current location: {name} — {description}"));
        let mods = authored
            .and_then(|row| row.get("modifies").and_then(Value::as_object))
            .or_else(|| {
                live.and_then(|row| row.pointer("/data/modifies").and_then(Value::as_object))
            });
        if let Some(mods) = mods {
            if !mods.is_empty() {
                let bits: Vec<String> = mods
                    .iter()
                    .map(|(key, value)| {
                        let n = value.as_i64().unwrap_or(0);
                        format!("{key} {n:+}")
                    })
                    .collect();
                place.push(format!(
                    "  environment shifts checks here: {}",
                    bits.join(", ")
                ));
            }
        }
    }
    let mut carry = Vec::new();
    if let Some(pc) = pc {
        let held: Vec<&str> = pc
            .pointer("/data/inventory")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|card| card.get("name").and_then(Value::as_str))
            .filter(|name| !name.is_empty())
            .collect();
        if !held.is_empty() {
            carry.push(format!(
                "The player is carrying now (authoritative): {}. These are in their hands or pack, not where they were found. If any place or object text above still puts one of them there, that text is out of date — do not repeat it.",
                held.join(", ")
            ));
        }
    }
    let threat = living_enemy_here(campaign, loc_id);
    let mut roster_rows = Vec::new();
    if let Some(entities) = entity_map(campaign) {
        for entity in entities.values() {
            let kind = entity_kind(entity);
            let here = entity_loc(entity).is_empty() || entity_loc(entity) == loc_id;
            let include = kind == "pc"
                || (kind == "npc" && here && entity_loc(entity) != "gone")
                || (kind == "enemy" && threat);
            if !include {
                continue;
            }
            let hp = entity
                .pointer("/data/hp")
                .map(json_display)
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| "None".into());
            let max_hp = entity
                .pointer("/data/max_hp")
                .or_else(|| entity.pointer("/data/hp"))
                .map(json_display)
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| "None".into());
            let ac = entity
                .pointer("/data/ac")
                .map(json_display)
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| "None".into());
            let vitals = if matches!(kind, "pc" | "enemy") {
                format!(", {hp}/{max_hp} hp, AC {ac}")
            } else {
                String::new()
            };
            roster_rows.push(format!(
                "  - {} ({}) [{kind}]{vitals}",
                entity.get("id").and_then(Value::as_str).unwrap_or(""),
                entity_name(entity)
            ));
        }
    }
    let mut roster = Vec::new();
    if !roster_rows.is_empty() {
        roster.push("Characters (use these exact ids or names as actor/target in actions):".into());
        roster.extend(roster_rows);
    }
    let mut resist = Vec::new();
    if let Some(entities) = entity_map(campaign) {
        for entity in entities.values() {
            if entity_kind(entity) != "enemy" || !threat {
                continue;
            }
            if let Some(res) = entity.pointer("/data/resist").and_then(Value::as_object) {
                if res.is_empty() {
                    continue;
                }
                let shifts: Vec<String> = res
                    .iter()
                    .map(|(key, value)| format!("{key} {:+}", value.as_i64().unwrap_or(0)))
                    .collect();
                resist.push(format!(
                    "  {} resists: {}",
                    entity_name(entity),
                    shifts.join(", ")
                ));
            }
        }
    }
    let mut npcs = Vec::new();
    let mut present = Vec::new();
    if let Some(entities) = entity_map(campaign) {
        for entity in entities.values() {
            if entity_kind(entity) != "npc" {
                continue;
            }
            let at = entity_loc(entity);
            if at == "gone" || (!at.is_empty() && at != loc_id) {
                continue;
            }
            present.push(entity);
        }
    }
    if !present.is_empty() {
        npcs.push("NPCs here (perform them; do not turn them into choices):".into());
        for npc in &present {
            let sheet = npc_sheet(npc).join("\n");
            npcs.push(format!("  {}", sheet.replace('\n', "\n  ")));
        }
    } else if entity_map(campaign)
        .is_some_and(|rows| rows.values().any(|entity| entity_kind(entity) == "npc"))
    {
        npcs.push("No NPC is here.".into());
    }
    let mut attitude = Vec::new();
    if !present.is_empty() {
        let present_ids: HashSet<&str> = present
            .iter()
            .filter_map(|npc| npc.get("id").and_then(Value::as_str))
            .collect();
        let links: Vec<&Value> = campaign
            .get("edges")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|edge| {
                edge.get("relation").and_then(Value::as_str) == Some("reacts_to")
                    && edge
                        .get("src")
                        .and_then(Value::as_str)
                        .is_some_and(|src| present_ids.contains(src))
            })
            .collect();
        if !links.is_empty() {
            attitude.push("Attitude links (play a shift only when it says MET):".into());
            let pc_id = pc
                .and_then(|row| row.get("id").and_then(Value::as_str))
                .unwrap_or("");
            for edge in links {
                let src = edge.get("src").and_then(Value::as_str).unwrap_or("");
                let dst = edge.get("dst").and_then(Value::as_str).unwrap_or("");
                let fact = campaign
                    .get("facts")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .find(|fact| fact.get("id").and_then(Value::as_str) == Some(dst));
                let met = fact.is_some_and(|fact| {
                    fact.get("known_by")
                        .and_then(Value::as_array)
                        .is_some_and(|rows| rows.iter().any(|id| id.as_str() == Some(pc_id)))
                });
                if met {
                    let text = fact
                        .and_then(|fact| fact.get("text").and_then(Value::as_str))
                        .unwrap_or("");
                    attitude.push(format!("  - {src} reacts to {dst} [MET]: {text}"));
                } else {
                    attitude.push(format!("  - {src} reacts to {dst} [not yet]"));
                }
            }
        }
    }
    json!({
        "head": head,
        "pc": pc_lines,
        "place": place,
        "carry": carry,
        "roster": roster,
        "resist": resist,
        "npcs": npcs,
        "attitude": attitude,
    })
}

fn first_pc(campaign: &Value) -> Option<&Value> {
    entity_map(campaign)?
        .values()
        .find(|entity| entity_kind(entity) == "pc")
}

fn living_enemy_here(campaign: &Value, loc_id: &str) -> bool {
    entity_map(campaign).is_some_and(|rows| {
        rows.values().any(|entity| {
            entity_kind(entity) == "enemy" && entity_loc(entity) == loc_id && entity_alive(entity)
        })
    })
}

fn npc_sheet(npc: &Value) -> Vec<String> {
    let name = entity_name(npc);
    let personality = npc
        .pointer("/data/personality")
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut lines = vec![format!("{name} — {personality}")
        .trim_end_matches(" —")
        .to_string()];
    if let Some(motivations) = npc.pointer("/data/motivations") {
        if !is_empty_json(motivations) {
            lines.push(format!("  wants: {}", py_list(motivations)));
        }
    }
    if let Some(relationships) = npc.pointer("/data/relationships") {
        if !is_empty_json(relationships) {
            lines.push(format!("  relations: {}", join_semi(relationships)));
        }
    }
    let knowledge = npc.pointer("/data/knowledge");
    if knowledge.is_none_or(is_empty_json) {
        if let Some(data) = npc.get("data") {
            let beats = npc_reference_beats(data, false);
            if let Some(beat) = beats.first() {
                lines.push(format!(
                    "  voice sample (how they talk — do not reuse its words): {beat}"
                ));
            }
        }
    }
    lines.push(
        "  speech: answer what was said; HARD CEILING below is law; graph will strip inventions"
            .into(),
    );
    lines
}

fn is_empty_json(value: &Value) -> bool {
    value.is_null() || value == &json!("") || value == &json!([]) || value == &json!({})
}

fn py_list(value: &Value) -> String {
    match value {
        Value::Array(rows) => {
            let bits: Vec<String> = rows
                .iter()
                .map(|row| match row {
                    Value::String(text) => format!("'{text}'"),
                    other => other.to_string(),
                })
                .collect();
            format!("[{}]", bits.join(", "))
        }
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn join_semi(value: &Value) -> String {
    match value {
        Value::Array(rows) => rows
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("; "),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn json_display(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        _ => String::new(),
    }
}

fn gate_face(gate: &Value) -> String {
    let Some(map) = gate.as_object() else {
        return String::new();
    };
    for (key, value) in map {
        if matches!(
            key.as_str(),
            "tag"
                | "ability"
                | "base_dc"
                | "env_mod"
                | "target_mod"
                | "choice"
                | "spent_mod"
                | "effective_dc"
                | "proficiency"
                | "excess"
                | "omen"
                | "partial"
                | "total"
                | "crit_at"
                | "outcome"
        ) {
            continue;
        }
        if value.is_number() {
            return format!("{key} {}", json_display(value));
        }
    }
    String::new()
}

fn pack_provenance(
    campaign: &Value,
    source: &str,
    node_id: &str,
    event_id: &str,
    utterance_id: &str,
    at: &str,
) -> Value {
    json!({
        "campaign_id": campaign.get("id").and_then(Value::as_str).unwrap_or(""),
        "scenario_id": campaign.get("scenario_id").and_then(Value::as_str).unwrap_or(""),
        "source": source,
        "node_id": node_id,
        "event_id": event_id,
        "utterance_id": utterance_id,
        "at": at,
    })
}

fn on_frame_warrant_ids(campaign: &Value) -> HashSet<String> {
    let mut ids = HashSet::new();
    let Some(edges) = campaign.get("edges").and_then(Value::as_array) else {
        return ids;
    };
    for edge in edges {
        if edge.get("relation").and_then(Value::as_str) != Some("on_frame")
            || edge.get("src").and_then(Value::as_str) != Some("__quorum__")
        {
            continue;
        }
        let Some(dst) = edge.get("dst").and_then(Value::as_str) else {
            continue;
        };
        if entity_of(campaign, dst).is_some_and(|entity| entity_kind(entity) == "warrant") {
            ids.insert(dst.to_string());
        }
    }
    ids
}

fn entity_data(entity: &Value) -> &Value {
    entity.get("data").unwrap_or(entity)
}

fn text_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.as_str().map(str::trim).filter(|text| !text.is_empty()))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Frame, ledger cites, seals, challenges, and the last protocol events.
pub fn protocol_pack(campaign: &Value, knower: &str, last_n: usize) -> Value {
    let mut ids = Vec::new();
    let mut lines = Vec::new();
    let mut entries = Vec::new();
    let mut frame_rows = Vec::new();
    let mut ledger_rows = Vec::new();
    let mut seal_rows = Vec::new();
    let mut challenge_rows = Vec::new();
    let mut event_rows = Vec::new();
    let mut utterance_rows = Vec::new();

    let section = |title: &str, lines: &mut Vec<String>, entries: &mut Vec<Value>| {
        lines.push(title.to_string());
        entries.push(json!({
            "line": title,
            "kind": "section",
            "provenance": pack_provenance(campaign, "engine", "", "", "", ""),
        }));
    };
    let content = |line: String,
                   kind: &str,
                   prov: Value,
                   pack_id: Option<&str>,
                   lines: &mut Vec<String>,
                   entries: &mut Vec<Value>,
                   ids: &mut Vec<String>| {
        lines.push(line.clone());
        entries.push(json!({"line": line, "kind": kind, "provenance": prov}));
        if let Some(id) = pack_id {
            ids.push(id.to_string());
        }
    };

    let meta = entity_of(campaign, "__quorum__");
    let state = meta.filter(|entity| entity_kind(entity) == "meta");
    let state_data = state.map(entity_data);
    let frame_ids = if state.is_some() {
        on_frame_warrant_ids(campaign)
    } else {
        HashSet::new()
    };

    let mut cite_ledger_ids = HashSet::new();
    if !frame_ids.is_empty() {
        section(
            "Quorum Frame (current warrants only):",
            &mut lines,
            &mut entries,
        );
        let mut ordered: Vec<String> = frame_ids.iter().cloned().collect();
        ordered.sort();
        for wid in ordered {
            let Some(entity) = entity_of(campaign, &wid) else {
                continue;
            };
            if entity_kind(entity) != "warrant" {
                continue;
            }
            let data = entity_data(entity);
            let text = data
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let cites = text_list(data.get("cites"));
            for cite in &cites {
                if cite.starts_with("qledger:") {
                    cite_ledger_ids.insert(cite.clone());
                } else {
                    cite_ledger_ids.insert(format!("qledger:{cite}"));
                }
            }
            let gap = data.get("gap").and_then(Value::as_bool).unwrap_or(false);
            let cite_bit = if !cites.is_empty() {
                format!(" cites=[{}]", cites.join(", "))
            } else if gap {
                " gap".into()
            } else {
                String::new()
            };
            let line = format!("  - {wid}: {text}{cite_bit}");
            let prov = pack_provenance(campaign, "engine", &wid, "", "", "");
            content(
                line,
                "warrant",
                prov.clone(),
                Some(&wid),
                &mut lines,
                &mut entries,
                &mut ids,
            );
            frame_rows.push(json!({
                "id": wid,
                "warrant_id": data.get("warrant_id").and_then(Value::as_str).unwrap_or(""),
                "text": text,
                "cites": cites,
                "gap": gap,
                "author": data.get("author").and_then(Value::as_str).unwrap_or(""),
                "provenance": prov,
            }));
        }
    }

    let mut cite_ids: Vec<String> = cite_ledger_ids.iter().cloned().collect();
    cite_ids.sort();
    for lid in cite_ids {
        let raw_id = lid.split_once(':').map(|(_, rest)| rest).unwrap_or(&lid);
        let mut text = String::new();
        let mut ledger_id = raw_id.to_string();
        let mut src_hint = String::new();
        if let Some(entity) = entity_of(campaign, &lid) {
            if entity_kind(entity) == "ledger_fact" {
                let data = entity_data(entity);
                text = data
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                ledger_id = data
                    .get("ledger_id")
                    .and_then(Value::as_str)
                    .unwrap_or(raw_id)
                    .to_string();
                src_hint = data
                    .get("source")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
            }
        } else if let Some(state) = state_data {
            if let Some(facts) = state.get("ledger").and_then(Value::as_array) {
                for fact in facts {
                    if fact.get("id").and_then(Value::as_str) == Some(raw_id) {
                        text = fact
                            .get("text")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        src_hint = fact
                            .get("source")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        break;
                    }
                }
            }
        }
        if text.is_empty() {
            continue;
        }
        if ledger_rows.is_empty() {
            section(
                "Cite closure (Ledger facts cited by Frame):",
                &mut lines,
                &mut entries,
            );
        }
        let source = if matches!(src_hint.as_str(), "engine" | "speech" | "gm") {
            src_hint.as_str()
        } else {
            "scenario"
        };
        let line = format!("  - {lid}: {text}");
        let prov = pack_provenance(campaign, source, &lid, "", "", "");
        content(
            line,
            "ledger_fact",
            prov.clone(),
            Some(&lid),
            &mut lines,
            &mut entries,
            &mut ids,
        );
        ledger_rows.push(json!({
            "id": lid,
            "ledger_id": ledger_id,
            "text": text,
            "provenance": prov,
        }));
    }

    let digest_ids: HashSet<String> = entity_map(campaign)
        .map(|rows| {
            rows.iter()
                .filter(|(_, entity)| entity_kind(entity) == "frame_digest")
                .map(|(id, _)| id.clone())
                .collect()
        })
        .unwrap_or_default();
    let sealed_edges: Vec<&Value> = campaign
        .get("edges")
        .and_then(Value::as_array)
        .map(|edges| {
            edges
                .iter()
                .filter(|edge| edge.get("relation").and_then(Value::as_str) == Some("sealed"))
                .collect()
        })
        .unwrap_or_default();
    let state_seals = state_data
        .and_then(|data| data.get("seals"))
        .and_then(Value::as_object);
    if !sealed_edges.is_empty() || state_seals.is_some_and(|seals| !seals.is_empty()) {
        section("Seals:", &mut lines, &mut entries);
        let mut seen_seal = HashSet::new();
        for edge in &sealed_edges {
            let src = edge.get("src").and_then(Value::as_str).unwrap_or("");
            let dst = edge.get("dst").and_then(Value::as_str).unwrap_or("");
            if !seen_seal.insert((src.to_string(), dst.to_string())) {
                continue;
            }
            let digest = entity_of(campaign, dst)
                .and_then(|entity| entity_data(entity).get("digest").and_then(Value::as_str))
                .unwrap_or(dst);
            let line = format!("  - {src} sealed → {digest}");
            let prov = pack_provenance(campaign, "engine", dst, "", "", "");
            content(
                line,
                "seal",
                prov.clone(),
                Some(dst),
                &mut lines,
                &mut entries,
                &mut ids,
            );
            seal_rows.push(json!({
                "actor": src,
                "digest_id": dst,
                "digest": digest,
                "provenance": prov,
            }));
        }
        if sealed_edges.is_empty() {
            if let Some(seals) = state_seals {
                for (actor, digest_value) in seals {
                    let digest = digest_value.as_str().unwrap_or("").trim();
                    if actor.is_empty() || digest.is_empty() {
                        continue;
                    }
                    let dig_id = format!("qdigest:{digest}");
                    let line = format!("  - {actor} sealed → {digest}");
                    let prov = pack_provenance(campaign, "engine", &dig_id, "", "", "");
                    content(
                        line,
                        "seal",
                        prov.clone(),
                        Some(&dig_id),
                        &mut lines,
                        &mut entries,
                        &mut ids,
                    );
                    seal_rows.push(json!({
                        "actor": actor,
                        "digest_id": dig_id,
                        "digest": digest,
                        "provenance": prov,
                    }));
                }
            }
        }
    }

    if let Some(state) = state_data {
        if let Some(challenges) = state.get("challenges").and_then(Value::as_array) {
            for challenge in challenges {
                let wid = challenge
                    .get("warrant")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if wid.is_empty() {
                    continue;
                }
                let nid = format!("qwarrant:{wid}");
                if !frame_ids.contains(&nid) && !frame_ids.contains(wid) {
                    continue;
                }
                let mut node = if frame_ids.contains(&nid) {
                    nid.clone()
                } else {
                    wid.to_string()
                };
                if !node.starts_with("qwarrant:") {
                    node = format!("qwarrant:{wid}");
                }
                challenge_rows.push(json!({
                    "warrant": wid,
                    "by": challenge.get("by").and_then(Value::as_str).unwrap_or(""),
                    "author": challenge.get("author").and_then(Value::as_str).unwrap_or(""),
                    "due_pulse": challenge.get("due_pulse").and_then(Value::as_i64).unwrap_or(0),
                    "provenance": pack_provenance(campaign, "engine", &node, "", "", ""),
                }));
            }
        }
        if !challenge_rows.is_empty() {
            section("Open challenges:", &mut lines, &mut entries);
            for row in &challenge_rows {
                let due = row.get("due_pulse").and_then(Value::as_i64).unwrap_or(0);
                let due_bit = if due != 0 {
                    format!(" due_pulse={due}")
                } else {
                    String::new()
                };
                let by = row.get("by").and_then(Value::as_str).unwrap_or("");
                let who = if by.is_empty() { "?" } else { by };
                let line = format!(
                    "  - warrant {} by {who}{due_bit}",
                    row.get("warrant").and_then(Value::as_str).unwrap_or("")
                );
                content(
                    line,
                    "challenge",
                    row.get("provenance").cloned().unwrap_or(json!({})),
                    None,
                    &mut lines,
                    &mut entries,
                    &mut ids,
                );
            }
        }
    }

    let reached: HashSet<String> = evidence_of_campaign(campaign, knower).into_iter().collect();
    let mut protocol_reach = reached;
    protocol_reach.extend(frame_ids.iter().cloned());
    protocol_reach.extend(cite_ledger_ids.iter().cloned());
    protocol_reach.extend(digest_ids);
    let pulse = state_data
        .and_then(|data| data.get("pulse"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if pulse != 0 {
        protocol_reach.insert(format!("qpulse:{pulse}"));
    }

    let event_ents: Vec<(String, &Value)> = entity_map(campaign)
        .map(|rows| {
            rows.iter()
                .filter(|(_, entity)| {
                    entity_kind(entity) == "event"
                        && entity_data(entity).get("type").and_then(Value::as_str)
                            == Some("quorum_move")
                })
                .map(|(id, entity)| (id.clone(), entity))
                .collect()
        })
        .unwrap_or_default();
    let by_eid: HashMap<String, &Value> = event_ents
        .iter()
        .map(|(_, entity)| {
            (
                entity_data(entity)
                    .get("event_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                *entity,
            )
        })
        .collect();
    let events = campaign
        .get("event_log")
        .or_else(|| campaign.get("events"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut ordered = Vec::new();
    for event in &events {
        let eid = event.get("id").and_then(Value::as_str).unwrap_or("");
        if let Some(entity) = by_eid.get(eid) {
            ordered.push(*entity);
        }
    }
    let seen_ev: HashSet<String> = ordered
        .iter()
        .filter_map(|entity| entity.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    for (id, entity) in &event_ents {
        if !seen_ev.contains(id) {
            ordered.push(*entity);
        }
    }

    let event_linked = |entity: &Value| {
        let data = entity_data(entity);
        if data.get("actor").and_then(Value::as_str) == Some(knower) {
            return true;
        }
        if pulse != 0 && data.get("pulse").and_then(Value::as_i64).unwrap_or(0) == pulse {
            return true;
        }
        let id = entity.get("id").and_then(Value::as_str).unwrap_or("");
        let targets: Vec<&str> = campaign
            .get("edges")
            .and_then(Value::as_array)
            .map(|edges| {
                edges
                    .iter()
                    .filter(|edge| {
                        edge.get("src").and_then(Value::as_str) == Some(id)
                            && edge.get("relation").and_then(Value::as_str) == Some("targets")
                    })
                    .filter_map(|edge| edge.get("dst").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        if targets.is_empty() {
            return true;
        }
        targets
            .iter()
            .any(|target| protocol_reach.contains(*target))
    };
    let linked: Vec<&Value> = ordered
        .into_iter()
        .filter(|entity| event_linked(entity))
        .collect();
    let recent = if last_n == 0 || linked.len() <= last_n {
        linked
    } else {
        linked[linked.len() - last_n..].to_vec()
    };
    if !recent.is_empty() {
        section(
            &format!("Recent protocol events (last {}):", recent.len()),
            &mut lines,
            &mut entries,
        );
        for entity in recent {
            let data = entity_data(entity);
            let id = entity.get("id").and_then(Value::as_str).unwrap_or("");
            let move_name = data
                .get("move")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let actor = data
                .get("actor")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let targets: Vec<&str> = campaign
                .get("edges")
                .and_then(Value::as_array)
                .map(|edges| {
                    edges
                        .iter()
                        .filter(|edge| {
                            edge.get("src").and_then(Value::as_str) == Some(id)
                                && edge.get("relation").and_then(Value::as_str) == Some("targets")
                        })
                        .filter_map(|edge| edge.get("dst").and_then(Value::as_str))
                        .collect()
                })
                .unwrap_or_default();
            let tgt = if targets.is_empty() {
                String::new()
            } else {
                format!(" → {}", targets.join(", "))
            };
            let label = if move_name.is_empty() {
                data.get("type").and_then(Value::as_str).unwrap_or("event")
            } else {
                move_name
            };
            let who = if actor.is_empty() {
                String::new()
            } else {
                format!(" by {actor}")
            };
            let line = format!("  - {label}{who}{tgt}");
            let event_id = data.get("event_id").and_then(Value::as_str).unwrap_or("");
            let source = data
                .get("source")
                .and_then(Value::as_str)
                .unwrap_or("engine");
            let at = data.get("ts").and_then(Value::as_str).unwrap_or("");
            let prov = pack_provenance(campaign, source, id, event_id, "", at);
            content(
                line,
                "event",
                prov.clone(),
                Some(id),
                &mut lines,
                &mut entries,
                &mut ids,
            );
            event_rows.push(json!({
                "id": id,
                "event_id": event_id,
                "move": move_name,
                "actor": actor,
                "targets": targets,
                "pulse": data.get("pulse").cloned().unwrap_or(Value::Null),
                "provenance": prov,
            }));
        }
    }

    let utt_ents: Vec<(String, &Value)> = entity_map(campaign)
        .map(|rows| {
            rows.iter()
                .filter(|(_, entity)| entity_kind(entity) == "utterance")
                .map(|(id, entity)| (id.clone(), entity))
                .collect()
        })
        .unwrap_or_default();
    let by_uid: HashMap<String, &Value> = utt_ents
        .iter()
        .map(|(_, entity)| {
            (
                entity_data(entity)
                    .get("utterance_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                *entity,
            )
        })
        .collect();
    let mut utt_ordered = Vec::new();
    if let Some(utterances) = campaign.get("utterances").and_then(Value::as_array) {
        for utterance in utterances {
            let uid = utterance
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if let Some(entity) = by_uid.get(uid) {
                utt_ordered.push(*entity);
            }
        }
    }
    let seen_utt: HashSet<String> = utt_ordered
        .iter()
        .filter_map(|entity| entity.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    for (id, entity) in &utt_ents {
        if !seen_utt.contains(id) {
            utt_ordered.push(*entity);
        }
    }
    let recent_utt = if last_n == 0 || utt_ordered.len() <= last_n {
        utt_ordered
    } else {
        utt_ordered[utt_ordered.len() - last_n..].to_vec()
    };
    if !recent_utt.is_empty() {
        section(
            &format!("Recent utterances (last {}):", recent_utt.len()),
            &mut lines,
            &mut entries,
        );
        for entity in recent_utt {
            let data = entity_data(entity);
            let id = entity.get("id").and_then(Value::as_str).unwrap_or("");
            let who = data.get("who").and_then(Value::as_str).unwrap_or("").trim();
            let text = data
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let uid = data
                .get("utterance_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let speaker = if who.is_empty() {
                String::new()
            } else {
                format!("{who}: ")
            };
            let line = if text.is_empty() {
                format!("  - {id}")
            } else {
                format!("  - {speaker}{text}")
            };
            let source = data
                .get("source")
                .and_then(Value::as_str)
                .unwrap_or("speech");
            let at = data.get("ts").and_then(Value::as_str).unwrap_or("");
            let prov = pack_provenance(campaign, source, id, "", uid, at);
            content(
                line,
                "utterance",
                prov.clone(),
                Some(id),
                &mut lines,
                &mut entries,
                &mut ids,
            );
            utterance_rows.push(json!({
                "id": id,
                "utterance_id": uid,
                "who": who,
                "text": text,
                "provenance": prov,
            }));
        }
    }

    json!({
        "ids": ids,
        "lines": lines,
        "entries": entries,
        "frame": frame_rows,
        "ledger_cites": ledger_rows,
        "seals": seal_rows,
        "challenges": challenge_rows,
        "events": event_rows,
        "utterances": utterance_rows,
    })
}

/// Drop any sentence the intended listeners are not all allowed to hear.
pub fn ground_text(campaign: &Value, text: &str, listeners: Option<&[String]>) -> String {
    if text.trim().is_empty() {
        return text.to_string();
    }
    let audience = match listeners {
        Some(rows) => rows.to_vec(),
        None => campaign
            .get("entities")
            .and_then(Value::as_object)
            .map(|rows| {
                rows.iter()
                    .filter(|(_, entity)| entity.get("kind").and_then(Value::as_str) == Some("pc"))
                    .map(|(id, _)| id.clone())
                    .collect()
            })
            .unwrap_or_default(),
    };
    let mut allowed: Option<HashSet<String>> = None;
    for who in &audience {
        let pack: HashSet<String> = evidence_of_campaign(campaign, who).into_iter().collect();
        allowed = Some(match allowed {
            Some(have) => have.intersection(&pack).cloned().collect(),
            None => pack,
        });
    }
    let allowed = allowed.unwrap_or_default();
    let phrases = forbidden_phrases(campaign, &allowed);
    let mut out_lines = Vec::new();
    for line in text.split('\n') {
        let mut kept = String::new();
        for sentence in sentences(line) {
            if sentence.trim().is_empty() {
                continue;
            }
            let lowered = sentence.to_lowercase();
            if phrases.iter().any(|phrase| phrase_in(&lowered, phrase)) {
                continue;
            }
            kept.push_str(&sentence);
        }
        out_lines.push(collapse_spaces(kept.trim()));
    }
    collapse_blank_lines(&out_lines.join("\n"))
}

fn sentences(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        current.push(ch);
        if matches!(ch, '.' | '!' | '?') {
            while matches!(chars.peek(), Some('.' | '!' | '?')) {
                current.push(chars.next().unwrap());
            }
            out.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn collapse_spaces(text: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for ch in text.chars() {
        if ch == ' ' || ch == '\t' {
            if !gap && !out.is_empty() {
                out.push(' ');
            }
            gap = true;
        } else {
            gap = false;
            out.push(ch);
        }
    }
    out
}

fn collapse_blank_lines(text: &str) -> String {
    let mut out = String::new();
    let mut newlines = 0;
    for ch in text.chars() {
        if ch == '\n' {
            newlines += 1;
            if newlines <= 2 {
                out.push('\n');
            }
        } else {
            newlines = 0;
            out.push(ch);
        }
    }
    out.trim().to_string()
}

fn forbidden_phrases(campaign: &Value, allowed: &HashSet<String>) -> Vec<Vec<String>> {
    let corpus = allowed_corpus(campaign, allowed);
    let mut phrases = Vec::new();
    let Some(entities) = campaign.get("entities").and_then(Value::as_object) else {
        return phrases;
    };
    for (id, entity) in entities {
        let kind = entity.get("kind").and_then(Value::as_str).unwrap_or("");
        if allowed.contains(id) || (kind != "object" && kind != "feature") {
            continue;
        }
        let mut raws = vec![entity
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()];
        let ident = if kind == "feature" {
            entity
                .pointer("/data/local_id")
                .and_then(Value::as_str)
                .unwrap_or("")
        } else {
            id.as_str()
        };
        if ident.contains('-') || ident.contains(' ') {
            raws.push(ident.to_string());
        }
        for raw in raws {
            if let Some(parts) = phrase_parts(&raw) {
                if !phrase_in(&corpus, &parts) {
                    phrases.push(parts);
                }
            }
        }
    }
    for (id, entity) in entities {
        if entity.get("kind").and_then(Value::as_str) != Some("object") || !allowed.contains(id) {
            continue;
        }
        let body = page_body(entity);
        if body.is_empty() || page_taught(campaign, id) {
            continue;
        }
        for sentence in sentences(&body) {
            let sent = sentence.trim().trim_end_matches(['.', '!', '?']);
            if sent.split_whitespace().count() < 4 {
                continue;
            }
            if let Some(parts) = phrase_parts(sent) {
                if !phrase_in(&corpus, &parts) {
                    phrases.push(parts);
                }
            }
        }
    }
    phrases
}

fn allowed_corpus(campaign: &Value, allowed: &HashSet<String>) -> String {
    let mut bits = Vec::new();
    if let Some(entities) = campaign.get("entities").and_then(Value::as_object) {
        for (id, entity) in entities {
            if !allowed.contains(id) {
                continue;
            }
            bits.push(
                entity
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            );
            let data = entity.get("data").cloned().unwrap_or(json!({}));
            let page = if entity.get("kind").and_then(Value::as_str) == Some("object") {
                page_body(entity)
            } else {
                String::new()
            };
            let taught = if page.is_empty() {
                true
            } else {
                page_taught(campaign, id)
            };
            for key in ["description", "text", "found", "personality", "motivations"] {
                let Some(value) = data.get(key).and_then(Value::as_str) else {
                    continue;
                };
                if value.is_empty() {
                    continue;
                }
                if key == "text" && !page.is_empty() && !taught {
                    continue;
                }
                bits.push(value.to_string());
            }
            match data.get("knowledge") {
                Some(Value::Array(rows)) => {
                    bits.extend(rows.iter().filter_map(Value::as_str).map(str::to_string));
                }
                Some(Value::String(text)) if !text.is_empty() => bits.push(text.clone()),
                _ => {}
            }
        }
    }
    if let Some(facts) = campaign.get("facts").and_then(Value::as_array) {
        for fact in facts {
            let id = fact.get("id").and_then(Value::as_str).unwrap_or("");
            if allowed.contains(id) {
                if let Some(text) = fact.get("text").and_then(Value::as_str) {
                    bits.push(text.to_string());
                }
            }
        }
    }
    bits.join(" ").to_lowercase()
}

fn page_taught(campaign: &Value, obj_id: &str) -> bool {
    let want = format!("clue-{obj_id}");
    campaign
        .get("facts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|fact| fact.get("id").and_then(Value::as_str) == Some(want.as_str()))
        .and_then(|fact| fact.get("known_by").and_then(Value::as_array))
        .is_some_and(|rows| !rows.is_empty())
}

fn page_body(entity: &Value) -> String {
    let mut parts = Vec::new();
    for key in ["text", "journal"] {
        if let Some(bit) = entity
            .pointer(&format!("/data/{key}"))
            .and_then(Value::as_str)
        {
            let bit = bit.trim();
            if !bit.is_empty() {
                parts.push(bit.to_string());
            }
        }
    }
    parts.join(" ")
}

fn phrase_parts(phrase: &str) -> Option<Vec<String>> {
    let parts: Vec<String> = phrase
        .trim()
        .to_lowercase()
        .split(|ch: char| ch.is_whitespace() || ch == '-')
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts)
    }
}

fn phrase_in(text: &str, parts: &[String]) -> bool {
    if parts.is_empty() {
        return false;
    }
    let bytes = text.as_bytes();
    let mut start = 0;
    while start < text.len() {
        if let Some(end) = match_parts(text, start, parts) {
            let before_ok = start == 0 || !is_word_byte(bytes[start - 1]);
            let after_ok = end == text.len() || !is_word_byte(bytes[end]);
            if before_ok && after_ok {
                return true;
            }
        }
        start += 1;
        while start < text.len() && !text.is_char_boundary(start) {
            start += 1;
        }
    }
    false
}

fn match_parts(text: &str, start: usize, parts: &[String]) -> Option<usize> {
    let mut at = start;
    for (index, part) in parts.iter().enumerate() {
        if !text[at..].starts_with(part) {
            return None;
        }
        at += part.len();
        if index + 1 == parts.len() {
            return Some(at);
        }
        let rest = &text[at..];
        let skip = rest
            .chars()
            .take_while(|ch| ch.is_whitespace() || *ch == '-')
            .map(char::len_utf8)
            .sum::<usize>();
        if skip == 0 {
            return None;
        }
        at += skip;
    }
    None
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
}

fn entity_map(campaign: &Value) -> Option<&serde_json::Map<String, Value>> {
    campaign.get("entities").and_then(Value::as_object)
}

fn entity_of<'a>(campaign: &'a Value, id: &str) -> Option<&'a Value> {
    entity_map(campaign).and_then(|rows| rows.get(id))
}

fn entity_kind(entity: &Value) -> &str {
    entity.get("kind").and_then(Value::as_str).unwrap_or("")
}

fn entity_name(entity: &Value) -> &str {
    entity.get("name").and_then(Value::as_str).unwrap_or("")
}

fn entity_loc(entity: &Value) -> &str {
    entity
        .pointer("/data/location")
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn display_name(campaign: &Value, id: &str) -> String {
    entity_of(campaign, id)
        .map(entity_name)
        .filter(|name| !name.is_empty())
        .unwrap_or(if id.is_empty() { "someone" } else { id })
        .to_string()
}

/// The player, and anyone standing in the same place.
pub fn speakers(campaign: &Value) -> Vec<String> {
    let loc = campaign
        .get("current_location")
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut ids = Vec::new();
    if let Some(rows) = entity_map(campaign) {
        for (id, entity) in rows {
            let kind = entity_kind(entity);
            if kind == "pc" || (kind == "npc" && entity_loc(entity) == loc) {
                ids.push(id.clone());
            }
        }
    }
    ids
}

/// What this NPC may say from knowledge and reached facts.
pub fn npc_ceiling(campaign: &Value, npc_id: &str) -> Vec<String> {
    let Some(entity) = entity_of(campaign, npc_id) else {
        return Vec::new();
    };
    let mut pack = Vec::new();
    match entity.pointer("/data/knowledge") {
        Some(Value::Array(rows)) => {
            for text in rows {
                let text = text.as_str().unwrap_or("").trim();
                if !text.is_empty() && !pack.iter().any(|have| have == text) {
                    pack.push(text.to_string());
                }
            }
        }
        Some(Value::String(text)) => {
            let text = text.trim();
            if !text.is_empty() {
                pack.push(text.to_string());
            }
        }
        _ => {}
    }
    let theirs: HashSet<String> = evidence_of_campaign(campaign, npc_id).into_iter().collect();
    if let Some(facts) = campaign.get("facts").and_then(Value::as_array) {
        for fact in facts {
            let id = fact.get("id").and_then(Value::as_str).unwrap_or("");
            let text = fact
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if theirs.contains(id) && !text.is_empty() && !pack.iter().any(|have| have == text) {
                pack.push(text.to_string());
            }
        }
    }
    pack
}

/// What this NPC can currently perceive where they stand.
pub fn npc_surroundings(campaign: &Value, npc_id: &str, recent_n: usize) -> Vec<String> {
    let Some(entity) = entity_of(campaign, npc_id) else {
        return Vec::new();
    };
    if entity_kind(entity) != "npc" {
        return Vec::new();
    }
    let loc_id = entity_loc(entity);
    if loc_id.is_empty() || loc_id == "gone" {
        return Vec::new();
    }
    let reached: HashSet<String> = evidence_of_campaign(campaign, npc_id).into_iter().collect();
    let mut lines = Vec::new();
    if let Some(loc) = entity_of(campaign, loc_id).filter(|_| reached.contains(loc_id)) {
        let desc = loc
            .pointer("/data/description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if desc.is_empty() {
            lines.push(format!("Place: {}.", entity_name(loc)));
        } else {
            lines.push(format!("Place: {}. {desc}", entity_name(loc)));
        }
    }
    let mut people = Vec::new();
    let mut reached_ids: Vec<&String> = reached.iter().collect();
    reached_ids.sort();
    for oid in reached_ids {
        let Some(other) = entity_of(campaign, oid) else {
            continue;
        };
        if other.get("id").and_then(Value::as_str) == Some(npc_id) || oid == npc_id {
            continue;
        }
        let kind = entity_kind(other);
        if kind != "pc" && kind != "npc" {
            continue;
        }
        if kind == "npc" && entity_loc(other) != loc_id {
            continue;
        }
        if kind == "pc" && campaign.get("current_location").and_then(Value::as_str) != Some(loc_id)
        {
            continue;
        }
        let mut held = Vec::new();
        if let Some(edges) = campaign.get("edges").and_then(Value::as_array) {
            for edge in edges {
                if edge.get("relation").and_then(Value::as_str) == Some("holds")
                    && edge.get("src").and_then(Value::as_str) == Some(oid.as_str())
                {
                    if let Some(dst) = edge.get("dst").and_then(Value::as_str) {
                        if reached.contains(dst) {
                            if let Some(item) = entity_of(campaign, dst) {
                                held.push(entity_name(item).to_string());
                            }
                        }
                    }
                }
            }
        }
        let mut bit = entity_name(other).to_string();
        if !held.is_empty() {
            bit.push_str(" (holding ");
            bit.push_str(&held.join(", "));
            bit.push(')');
        }
        people.push(bit);
    }
    if !people.is_empty() {
        lines.push(format!("People in sight: {}", people.join("; ")));
    }
    let mut feats = Vec::new();
    if entity_of(campaign, loc_id).is_some() {
        if let Some(edges) = campaign.get("edges").and_then(Value::as_array) {
            for edge in edges {
                if edge.get("src").and_then(Value::as_str) != Some(loc_id)
                    || edge.get("relation").and_then(Value::as_str) != Some("has_feature")
                {
                    continue;
                }
                let Some(dst) = edge.get("dst").and_then(Value::as_str) else {
                    continue;
                };
                let Some(feat) = entity_of(campaign, dst) else {
                    continue;
                };
                if !reached.contains(dst) {
                    continue;
                }
                let local = feat
                    .pointer("/data/local_id")
                    .and_then(Value::as_str)
                    .unwrap_or(dst);
                let text = feat
                    .pointer("/data/text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if text.is_empty() {
                    feats.push(format!("{local} ({})", entity_name(feat)));
                } else {
                    feats.push(format!("{local} ({}): {text}", entity_name(feat)));
                }
            }
        }
    }
    if !feats.is_empty() {
        lines.push(format!("Places in sight: {}", feats.join("; ")));
    }
    let mut found = Vec::new();
    if let Some(edges) = campaign.get("edges").and_then(Value::as_array) {
        for edge in edges {
            if edge.get("relation").and_then(Value::as_str) != Some("located_at")
                || edge.get("dst").and_then(Value::as_str) != Some(loc_id)
            {
                continue;
            }
            let Some(src) = edge.get("src").and_then(Value::as_str) else {
                continue;
            };
            if let Some(obj) = entity_of(campaign, src).filter(|_| reached.contains(src)) {
                found.push(format!("{src} ({})", entity_name(obj)));
            }
        }
    }
    if !found.is_empty() {
        lines.push(format!("Things in sight: {}", found.join("; ")));
    }
    let mut foes = Vec::new();
    let mut foe_ids: Vec<&String> = reached.iter().collect();
    foe_ids.sort();
    for oid in foe_ids {
        if let Some(foe) = entity_of(campaign, oid) {
            if entity_kind(foe) == "enemy" && entity_alive(foe) {
                foes.push(entity_name(foe).to_string());
            }
        }
    }
    if !foes.is_empty() {
        lines.push(format!("Threat in sight: {}", foes.join("; ")));
    }
    let changes = recent_changes_at(campaign, loc_id, recent_n);
    if !changes.is_empty() {
        lines.push("Recent changes here:".into());
        for text in changes {
            lines.push(format!("  - {text}"));
        }
    }
    lines
}

fn recent_changes_at(campaign: &Value, loc_id: &str, limit: usize) -> Vec<String> {
    if loc_id.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut here: HashSet<String> = HashSet::from([loc_id.to_string()]);
    if let Some(rows) = entity_map(campaign) {
        for (id, entity) in rows {
            let kind = entity_kind(entity);
            let standing = (kind == "npc" || kind == "enemy") && entity_loc(entity) == loc_id
                || kind == "pc"
                    && campaign.get("current_location").and_then(Value::as_str) == Some(loc_id);
            if standing {
                here.insert(id.clone());
            }
        }
    }
    if let Some(edges) = campaign.get("edges").and_then(Value::as_array) {
        for edge in edges {
            let relation = edge.get("relation").and_then(Value::as_str).unwrap_or("");
            let src = edge.get("src").and_then(Value::as_str).unwrap_or("");
            let dst = edge.get("dst").and_then(Value::as_str).unwrap_or("");
            if relation == "located_at" && dst == loc_id {
                here.insert(src.to_string());
            } else if relation == "holds" && here.contains(src) {
                here.insert(dst.to_string());
            }
        }
    }
    let skip = [
        "glance",
        "look",
        "roll_round",
        "face_point_spent",
        "face_points_earned",
        "dice_forged",
        "dice_kept",
        "vitals_chosen",
        "level_up",
        "journal",
        "journal_review",
        "quorum_move",
    ];
    let events = campaign
        .get("event_log")
        .or_else(|| campaign.get("events"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for event in events.iter().rev() {
        if out.len() >= limit {
            break;
        }
        let etype = event.get("type").and_then(Value::as_str).unwrap_or("");
        if skip.contains(&etype) {
            continue;
        }
        let payload = event.get("payload").cloned().unwrap_or(json!({}));
        if !payload.is_object() {
            continue;
        }
        let mut involved = HashSet::new();
        for key in [
            "actor", "entity", "target", "item", "from", "to", "npc", "location", "captain",
        ] {
            if let Some(value) = payload.get(key).and_then(Value::as_str) {
                if !value.is_empty() {
                    involved.insert(value.to_string());
                }
            }
        }
        let at_place = (etype == "move"
            && payload.get("to").and_then(Value::as_str) == Some(loc_id))
            || (etype == "arrive"
                && payload.get("location").and_then(Value::as_str) == Some(loc_id));
        if !at_place && involved.is_disjoint(&here) {
            continue;
        }
        let line = format_scene_change(campaign, etype, &payload);
        if !line.is_empty() && !out.contains(&line) {
            out.push(line);
        }
    }
    out
}

fn format_scene_change(campaign: &Value, etype: &str, payload: &Value) -> String {
    let actor_id = payload
        .get("actor")
        .and_then(Value::as_str)
        .or_else(|| payload.get("entity").and_then(Value::as_str))
        .or_else(|| payload.get("from").and_then(Value::as_str))
        .unwrap_or("");
    let actor = display_name(campaign, actor_id);
    match etype {
        "take" => format!(
            "{actor} took {}.",
            display_name(
                campaign,
                payload.get("item").and_then(Value::as_str).unwrap_or("")
            )
        ),
        "item_transfer" => format!(
            "{} moved from {actor} to {}.",
            display_name(
                campaign,
                payload.get("item").and_then(Value::as_str).unwrap_or("")
            ),
            display_name(
                campaign,
                payload.get("to").and_then(Value::as_str).unwrap_or("")
            )
        ),
        "examine" => {
            let target = payload
                .get("target")
                .and_then(Value::as_str)
                .or_else(|| payload.get("feature").and_then(Value::as_str))
                .or_else(|| payload.get("item").and_then(Value::as_str));
            if let Some(target) = target.filter(|value| !value.is_empty()) {
                format!("{actor} examined {}.", display_name(campaign, target))
            } else {
                format!("{actor} examined something here.")
            }
        }
        "read" => format!(
            "{actor} read {}.",
            display_name(
                campaign,
                payload
                    .get("item")
                    .and_then(Value::as_str)
                    .or_else(|| payload.get("target").and_then(Value::as_str))
                    .unwrap_or("")
            )
        ),
        "arrive" | "move" => {
            let dest = payload
                .get("to")
                .and_then(Value::as_str)
                .or_else(|| payload.get("location").and_then(Value::as_str));
            if let Some(dest) = dest.filter(|value| !value.is_empty()) {
                format!("{actor} arrived at {}.", display_name(campaign, dest))
            } else {
                format!("{actor} moved.")
            }
        }
        "depart" => format!("{actor} left this place."),
        "remain" => {
            if payload.get("captain").and_then(Value::as_str) == Some("left") {
                "The skiffman cast off and left.".into()
            } else if payload
                .get("threat")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                "Threat rose here.".into()
            } else {
                String::new()
            }
        }
        "strike" => format!(
            "{actor} struck {}.",
            display_name(
                campaign,
                payload.get("target").and_then(Value::as_str).unwrap_or("")
            )
        ),
        "damage" => format!(
            "{} took damage.",
            display_name(
                campaign,
                payload.get("target").and_then(Value::as_str).unwrap_or("")
            )
        ),
        "death" => format!(
            "{} fell.",
            display_name(
                campaign,
                payload
                    .get("entity")
                    .and_then(Value::as_str)
                    .or_else(|| payload.get("target").and_then(Value::as_str))
                    .unwrap_or("")
            )
        ),
        "talk" => {
            let other = payload
                .get("npc")
                .and_then(Value::as_str)
                .or_else(|| payload.get("to").and_then(Value::as_str))
                .or_else(|| payload.get("target").and_then(Value::as_str));
            if let Some(other) = other.filter(|value| !value.is_empty()) {
                format!("{actor} spoke with {}.", display_name(campaign, other))
            } else {
                format!("{actor} spoke here.")
            }
        }
        "improvised" => format!(
            "{actor} improvised with {}.",
            display_name(
                campaign,
                payload.get("item").and_then(Value::as_str).unwrap_or("")
            )
        ),
        _ => String::new(),
    }
}

fn npc_reference_beats(data: &Value, outcomes: bool) -> Vec<String> {
    let Some(lines) = data.get("lines").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut beats = Vec::new();
    for (key, value) in lines {
        let Some(text) = value.as_str() else {
            continue;
        };
        if key.ends_with("_dc") || key.ends_with("_sfx") {
            continue;
        }
        if !outcomes && outcome_line_key(key) {
            continue;
        }
        let mut text = text.trim().to_string();
        if !outcomes {
            let spoken = quoted_speech(&text);
            if !spoken.is_empty() {
                text = spoken.join(" ");
            }
        }
        if text.len() >= 24 {
            beats.push(text);
        }
    }
    beats
}

fn outcome_line_key(key: &str) -> bool {
    key.starts_with("stay")
        || key.starts_with("plea_")
        || key.starts_with("knife_")
        || key.starts_with("wait_")
        || key.ends_with("_success")
        || key.ends_with("_fail")
        || key.ends_with("_again")
        || key.ends_with("_hold")
        || key.ends_with("_resolve")
        || key.ends_with("_finesse")
        || key.ends_with("_dc")
        || key.ends_with("_sfx")
}

fn quoted_speech(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '"' || chars[i] == '“' {
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != '"' && chars[i] != '“' && chars[i] != '”' {
                i += 1;
            }
            let spoken: String = chars[start..i].iter().collect();
            let spoken = spoken.trim();
            if !spoken.is_empty() {
                out.push(spoken.to_string());
            }
            if i < chars.len() {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}

fn word_tokens(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '\'' {
            current.push(ch);
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn npc_forbidden_phrases(campaign: &Value, npc_id: &str, ceiling: &[String]) -> Vec<Vec<String>> {
    let mut allowed = ceiling.join(" ").to_lowercase();
    if let Some(entity) = entity_of(campaign, npc_id) {
        for key in ["personality", "motivations", "name"] {
            if let Some(value) = entity
                .pointer(&format!("/data/{key}"))
                .and_then(Value::as_str)
            {
                if !value.is_empty() {
                    allowed.push(' ');
                    allowed.push_str(&value.to_lowercase());
                }
            }
        }
        allowed.push(' ');
        allowed.push_str(&entity_name(entity).to_lowercase());
        if let Some(data) = entity.get("data") {
            for beat in npc_reference_beats(data, true) {
                allowed.push(' ');
                allowed.push_str(&beat.to_lowercase());
            }
        }
    }
    let mut phrases = Vec::new();
    let mut seen = HashSet::new();
    let mut add_secret = |text: &str| {
        let raw = text.trim();
        if raw.split_whitespace().count() < 4 {
            return;
        }
        let words = word_tokens(&raw.to_lowercase());
        if words.len() < 4 {
            return;
        }
        for width in [6, 5, 4] {
            if words.len() < width {
                continue;
            }
            for i in 0..=words.len() - width {
                let span = words[i..i + width].join(" ");
                if seen.contains(&span) || allowed.contains(&span) {
                    continue;
                }
                if let Some(parts) = phrase_parts(&span) {
                    seen.insert(span);
                    phrases.push(parts);
                    return;
                }
            }
        }
    };
    if let Some(rows) = entity_map(campaign) {
        for (id, entity) in rows {
            if entity_kind(entity) != "npc" || id == npc_id {
                continue;
            }
            for line in npc_ceiling(campaign, id) {
                add_secret(&line);
            }
        }
    }
    let theirs: HashSet<String> = evidence_of_campaign(campaign, npc_id).into_iter().collect();
    if let Some(facts) = campaign.get("facts").and_then(Value::as_array) {
        for fact in facts {
            let id = fact.get("id").and_then(Value::as_str).unwrap_or("");
            let text = fact.get("text").and_then(Value::as_str).unwrap_or("");
            if theirs.contains(id) || text.is_empty() {
                continue;
            }
            let kind = fact.get("kind").and_then(Value::as_str).unwrap_or("");
            let known_by = fact
                .get("known_by")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let known = known_by.iter().any(|who| who.as_str() == Some(npc_id));
            if kind == "gm" || kind == "secret" || !known {
                add_secret(text);
            }
        }
    }
    phrases
}

fn proper_base(word: &str) -> String {
    let lower = word.to_lowercase();
    for suffix in ["'d", "'ll", "'re", "'ve", "'s", "'m"] {
        if lower.ends_with(suffix) && word.len() > suffix.len() {
            return word[..word.len() - suffix.len()].to_string();
        }
    }
    word.to_string()
}

fn invented_proper_nouns(sentence: &str, allowed_corpus: &str) -> bool {
    let corpus = allowed_corpus.to_lowercase();
    let ok = [
        "The", "A", "An", "And", "But", "Or", "If", "When", "Then", "You", "Your", "He", "She",
        "They", "His", "Her", "Their", "I", "We", "It", "Its", "This", "That", "There", "Here",
        "What", "Why", "How", "Where", "Who", "Aye", "Yes", "No", "Sir", "Captain", "Fog",
    ];
    let chars: Vec<char> = sentence.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let boundary = i == 0 || !chars[i - 1].is_ascii_alphanumeric();
        if boundary && chars[i].is_ascii_uppercase() {
            let start = i;
            i += 1;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '\'' || chars[i] == '-')
            {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if word.len() >= 3 {
                let base = proper_base(&word);
                if ok.iter().any(|item| *item == word || *item == base) {
                    continue;
                }
                if !corpus.contains(&word.to_lowercase()) && !corpus.contains(&base.to_lowercase())
                {
                    return true;
                }
            }
        } else {
            i += 1;
        }
    }
    false
}

/// Drop NPC speech that names unreached content, another person's secret, or new lore.
pub fn ground_npc_speech(campaign: &Value, text: &str, npc_id: &str) -> String {
    if text.trim().is_empty() || npc_id.is_empty() {
        return text.to_string();
    }
    let base = ground_text(campaign, text, None);
    if base.trim().is_empty() {
        return String::new();
    }
    let ceiling = npc_ceiling(campaign, npc_id);
    let forbidden = npc_forbidden_phrases(campaign, npc_id, &ceiling);
    let mut scene_allowed = HashSet::new();
    for knower in speakers(campaign) {
        scene_allowed.extend(evidence_of_campaign(campaign, &knower));
    }
    let scene_corpus = allowed_corpus(campaign, &scene_allowed);
    let mut allowed = format!("{} {scene_corpus}", ceiling.join(" ")).to_lowercase();
    if let Some(entity) = entity_of(campaign, npc_id) {
        allowed.push(' ');
        allowed.push_str(&entity_name(entity).to_lowercase());
        if let Some(data) = entity.get("data") {
            for beat in npc_reference_beats(data, true) {
                allowed.push(' ');
                allowed.push_str(&beat.to_lowercase());
            }
        }
    }
    let mut kept = Vec::new();
    for line in base.split('\n') {
        for sentence in sentences(line) {
            let sentence = sentence.trim();
            if sentence.is_empty() {
                continue;
            }
            let lowered = sentence.to_lowercase();
            if forbidden.iter().any(|phrase| phrase_in(&lowered, phrase)) {
                continue;
            }
            if invented_proper_nouns(sentence, &allowed) {
                continue;
            }
            kept.push(sentence.to_string());
        }
    }
    kept.join(" ").trim().to_string()
}

/// Evidence lines, NPC ceilings, and the protocol pack the GM may read.
pub fn describe_lines(campaign: &Value, knower: &str) -> Vec<String> {
    let mut lines = describe_pack(campaign, knower);
    let loc_id = campaign
        .get("current_location")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !loc_id.is_empty() {
        if let Some(entities) = entity_map(campaign) {
            for other in entities.values() {
                if entity_kind(other) != "npc" || entity_loc(other) != loc_id {
                    continue;
                }
                let npc_id = other.get("id").and_then(Value::as_str).unwrap_or("");
                let name = entity_name(other);
                let seen = npc_surroundings(campaign, npc_id, 5);
                if !seen.is_empty() {
                    lines.push(format!(
                        "What {name} perceives here (live — updates as the place changes; react in character):"
                    ));
                    for text in seen {
                        if text.starts_with("Recent changes here:") || text.starts_with("  - ") {
                            lines.push(format!("  {text}"));
                        } else {
                            lines.push(format!("  - {text}"));
                        }
                    }
                }
                let pack = npc_ceiling(campaign, npc_id);
                if !pack.is_empty() {
                    lines.push(format!(
                        "What {name} knows and may say (HARD CEILING — invent nothing beyond this):"
                    ));
                    for text in pack {
                        lines.push(format!("  - {text}"));
                    }
                    continue;
                }
                if let Some(data) = other.get("data") {
                    let beats = npc_reference_beats(data, false);
                    if let Some(beat) = beats.first() {
                        lines.push(format!(
                            "How {name} talks (voice sample only — do not reuse its words; answer what the player just said):"
                        ));
                        lines.push(format!("  - {beat}"));
                    }
                }
            }
        }
    }
    let proto = protocol_pack(campaign, knower, 10);
    if let Some(proto_lines) = proto.get("lines").and_then(Value::as_array) {
        if !proto_lines.is_empty() {
            for line in proto_lines {
                if let Some(text) = line.as_str() {
                    lines.push(text.to_string());
                }
            }
        }
    }
    lines
}

fn extend_lines(lines: &mut Vec<String>, value: &Value, key: &str) {
    if let Some(rows) = value.get(key).and_then(Value::as_array) {
        for row in rows {
            if let Some(text) = row.as_str() {
                lines.push(text.to_string());
            }
        }
    }
}

/// The GM pack from the campaign, the authored places, and the play book.
pub fn context_block(campaign: &Value, scenario: &Value, book: &Value) -> String {
    let scene = context_scene(campaign, scenario);
    let play = crate::context_play::lines(campaign, book);
    let mut lines = Vec::new();
    extend_lines(&mut lines, &scene, "head");
    extend_lines(&mut lines, &play, "protocol");
    extend_lines(&mut lines, &play, "attempt");
    extend_lines(&mut lines, &scene, "pc");
    extend_lines(&mut lines, &play, "combat");
    let loc = campaign
        .get("current_location")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !loc.is_empty() {
        extend_lines(&mut lines, &scene, "place");
        extend_lines(&mut lines, &play, "light");
        extend_lines(&mut lines, &play, "exits");
        lines.extend(describe_lines(campaign, "pc"));
    }
    extend_lines(&mut lines, &scene, "carry");
    extend_lines(&mut lines, &scene, "roster");
    extend_lines(&mut lines, &play, "dice");
    extend_lines(&mut lines, &scene, "resist");
    extend_lines(&mut lines, &scene, "npcs");
    extend_lines(&mut lines, &scene, "attitude");
    extend_lines(&mut lines, &play, "captain");
    extend_lines(&mut lines, &play, "seen");
    extend_lines(&mut lines, &play, "pages");
    extend_lines(&mut lines, &play, "quiet");
    lines.extend(context_tail(campaign));
    lines.join("\n")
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
    fn ground_text_drops_a_name_the_walk_did_not_reach() {
        let mut campaign = campaign(true);
        campaign["entities"]["chart"] = json!({
            "id": "chart",
            "kind": "object",
            "name": "Harbour Chart",
            "data": {"location": "hall"}
        });
        campaign["entities"]["barrel"] = json!({
            "id": "barrel",
            "kind": "object",
            "name": "Wax-sealed Barrel",
            "data": {"location": "hall"}
        });
        campaign["edges"] = json!([
            {"src": "pc", "dst": "secret", "relation": "knows", "data": {}},
            {"src": "barrel", "dst": "hall", "relation": "located_at", "data": {}}
        ]);
        let said = ground_text(
            &campaign,
            "The wax on the barrel is red. The Harbour Chart is folded under it. The iron die comes up blank.",
            None,
        );
        assert!(said.contains("wax on the barrel"));
        assert!(said.contains("iron die"));
        assert!(!said.contains("Harbour Chart"));
        assert!(!said.to_lowercase().contains("chart"));
    }

    #[test]
    fn npc_ceiling_and_surroundings_stay_with_what_the_walk_reached() {
        let campaign = campaign(true);
        let ceiling = npc_ceiling(&campaign, "guide");
        assert!(ceiling
            .iter()
            .any(|line| line.contains("fog is not natural")));
        let seen = npc_surroundings(&campaign, "guide", 5);
        assert!(seen.iter().any(|line| line.starts_with("People in sight:")));
        assert!(seen.iter().any(|line| line.contains("Ada")));
        let spoken = ground_npc_speech(
            &campaign,
            "The fog is not natural. The bell is a prison for the Hidden King beneath the hall.",
            "guide",
        );
        assert!(spoken.to_lowercase().contains("fog is not natural"));
        assert!(!spoken.to_lowercase().contains("prison"));
        assert!(!spoken.to_lowercase().contains("king"));
    }

    #[test]
    fn context_tail_lists_objectives_rolls_and_events() {
        let campaign = json!({
            "objectives": {
                "find-the-inn": {
                    "status": "open",
                    "description": "Find lodging before night."
                }
            },
            "roll_log": [{
                "purpose": "search",
                "formula": "1d6+1",
                "total": 12,
                "outcome": "hit"
            }],
            "event_log": [
                {
                    "type": "ability_used",
                    "payload": {
                        "item": "lantern",
                        "ability": "search",
                        "gate": {
                            "face": 11,
                            "proficiency": 1,
                            "total": 12,
                            "effective_dc": 10,
                            "outcome": "hit",
                            "base_dc": 12,
                            "env_mod": -2,
                            "target_mod": 0
                        }
                    }
                },
                {"type": "move", "payload": {}}
            ]
        });
        let lines = context_tail(&campaign);
        assert!(lines
            .iter()
            .any(|line| line.contains("Find lodging before night.")));
        assert!(lines
            .iter()
            .any(|line| line.contains("search: 1d6+1 = 12 (hit)")));
        assert!(lines
            .iter()
            .any(|line| line.contains("lantern.search: face 11")));
        assert!(lines.iter().any(|line| line.contains("env -2")));
        assert!(lines
            .iter()
            .any(|line| line == "Recent events: ability_used, move"));
        let mut changed = campaign.clone();
        changed["objectives"]["find-the-inn"]["description"] =
            json!("The receipt names the Harbour Inn.");
        let after = context_tail(&changed);
        assert!(after
            .iter()
            .any(|line| line.contains("The receipt names the Harbour Inn.")));
        assert!(!after
            .iter()
            .any(|line| line.contains("Find lodging before night.")));
    }

    #[test]
    fn protocol_pack_keeps_the_frame_and_drops_an_off_frame_warrant() {
        let campaign = json!({
            "id": "played",
            "scenario_id": "accord",
            "entities": {
                "pc": {"id": "pc", "kind": "pc", "name": "Ada", "data": {"location": "hall"}},
                "__quorum__": {"id": "__quorum__", "kind": "meta", "name": "table", "data": {"pulse": 2, "ledger": [{"id": "seed-carrier", "text": "Carrier handshake holds"}]}},
                "qwarrant:w-live": {"id": "qwarrant:w-live", "kind": "warrant", "name": "live", "data": {"text": "On the Frame", "cites": ["seed-carrier"], "warrant_id": "w-live"}},
                "qwarrant:w-off": {"id": "qwarrant:w-off", "kind": "warrant", "name": "off", "data": {"text": "Off the Frame", "cites": []}},
                "qledger:seed-carrier": {"id": "qledger:seed-carrier", "kind": "ledger_fact", "name": "seed", "data": {"text": "Carrier handshake holds", "ledger_id": "seed-carrier"}},
                "qev:1": {"id": "qev:1", "kind": "event", "name": "propose", "data": {"type": "quorum_move", "event_id": "e1", "move": "propose", "actor": "pc", "pulse": 2, "source": "engine"}},
                "qutt:1": {"id": "qutt:1", "kind": "utterance", "name": "speech", "data": {"utterance_id": "u1", "who": "pc", "text": "I Seal the Frame", "source": "speech"}}
            },
            "edges": [
                {"src": "__quorum__", "dst": "qwarrant:w-live", "relation": "on_frame", "data": {}},
                {"src": "qev:1", "dst": "qwarrant:w-live", "relation": "targets", "data": {}}
            ],
            "event_log": [{"id": "e1", "type": "quorum_move", "payload": {}}],
            "utterances": [{"id": "u1", "role": "player", "who": "pc", "text": "I Seal the Frame"}]
        });
        let pack = protocol_pack(&campaign, "pc", 10);
        let blob = pack["lines"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(blob.contains("Quorum Frame"));
        assert!(blob.contains("qwarrant:w-live"));
        assert!(!blob.contains("qwarrant:w-off"));
        assert!(blob.contains("Cite closure"));
        assert!(blob.contains("Recent protocol events"));
        assert_eq!(pack["frame"][0]["provenance"]["scenario_id"], "accord");
        assert_eq!(pack["utterances"][0]["utterance_id"], "u1");
    }

    #[test]
    fn context_scene_names_the_place_and_who_is_here() {
        let campaign = json!({
            "ruleset": "lantern",
            "current_location": "quay",
            "entities": {
                "pc": {"id": "pc", "kind": "pc", "name": "Ada", "data": {
                    "hp": 8, "max_hp": 8, "ac": 12, "background": "A courier.",
                    "inventory": [{"name": "Letter"}]
                }},
                "quay": {"id": "quay", "kind": "location", "name": "Quay", "data": {
                    "description": "Wet boards."
                }},
                "guide": {"id": "guide", "kind": "npc", "name": "Guide", "data": {
                    "location": "quay", "personality": "Quiet.",
                    "motivations": ["Keep the lamp lit"]
                }},
                "away": {"id": "away", "kind": "npc", "name": "Away", "data": {
                    "location": "gone"
                }}
            },
            "edges": [{"src": "guide", "dst": "lamp-lit", "relation": "reacts_to"}],
            "facts": [{"id": "lamp-lit", "text": "The lamp is lit.", "known_by": []}]
        });
        let scene = context_scene(
            &campaign,
            &json!({"title": "Harbour", "ruleset": "lantern", "description": "Fog."}),
        );
        let blob = scene.to_string();
        assert!(blob.contains("# Harbour — lantern"));
        assert!(blob.contains("The player character is Ada."));
        assert!(blob.contains("Current location: Quay — Wet boards."));
        assert!(blob.contains("Letter"));
        assert!(blob.contains("guide (Guide)"));
        assert!(blob.contains("Guide — Quiet."));
        assert!(!blob.contains("Away"));
        assert!(blob.contains("guide reacts to lamp-lit [not yet]"));
        let mut learned = campaign.clone();
        learned["facts"][0]["known_by"] = json!(["pc"]);
        let after = context_scene(
            &learned,
            &json!({"title": "Harbour", "ruleset": "lantern", "description": "Fog."}),
        );
        assert!(after.to_string().contains("guide reacts to lamp-lit [MET]"));
    }

    #[test]
    fn context_block_hides_an_unreached_chart_and_keeps_the_place() {
        let campaign = json!({
            "ruleset": "lantern",
            "current_location": "quay",
            "entities": {
                "pc": {"id": "pc", "kind": "pc", "name": "Ada", "data": {
                    "hp": 8, "max_hp": 8, "ac": 12, "known_places": ["quay"]
                }},
                "quay": {"id": "quay", "kind": "location", "name": "Quay", "data": {
                    "description": "Wet boards."
                }},
                "chart": {"id": "chart", "kind": "object", "name": "Harbour Chart", "data": {
                    "location": "quay"
                }}
            },
            "edges": [{"src": "chart", "dst": "quay", "relation": "located_at"}]
        });
        let block = context_block(
            &campaign,
            &json!({"title": "Harbour", "ruleset": "lantern", "description": "Fog."}),
            &json!({"locations": {"quay": {"name": "Quay", "exits": []}}}),
        );
        assert!(block.contains("# Harbour — lantern"));
        assert!(block.contains("Current location: Quay — Wet boards."));
        assert!(!block.contains("Harbour Chart"));
        assert!(!block.contains("chart"));
        let mut found = campaign.clone();
        found["edges"]
            .as_array_mut()
            .unwrap()
            .push(json!({"src": "pc", "dst": "chart", "relation": "knows"}));
        let after = context_block(
            &found,
            &json!({"title": "Harbour", "ruleset": "lantern", "description": "Fog."}),
            &json!({"locations": {"quay": {"name": "Quay", "exits": []}}}),
        );
        assert!(after.contains("Harbour Chart"));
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
