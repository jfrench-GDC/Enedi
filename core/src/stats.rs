//! Playtest inspection reads on the live campaign connection.
//!
//! Python used to issue these SELECT statements through the host handle.
//! The queries stay here so the host adapter does not own the SQL.

use crate::catalogue_play::live::Stop;
use crate::catalogue_play::playtest::{self, Batch};
use crate::store::Store;
use rusqlite::{params_from_iter, types::Value as SqlValue, Connection};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct RunFilter {
    pub scenario_id: String,
    pub source: Option<String>,
    pub revision: Option<String>,
    pub deterministic: Option<bool>,
    pub campaign_id: Option<String>,
}

impl RunFilter {
    pub fn from_json(raw: &Value) -> Result<Self, String> {
        let scenario_id = raw
            .get("scenario_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if scenario_id.is_empty() {
            return Err("stats filter needs scenario_id".into());
        }
        Ok(Self {
            scenario_id,
            source: optional_text(raw.get("source")),
            revision: optional_text(raw.get("revision")),
            deterministic: raw.get("deterministic").and_then(Value::as_bool),
            campaign_id: optional_text(raw.get("campaign_id")),
        })
    }

    fn where_clause(&self) -> (String, Vec<SqlValue>) {
        let mut terms = vec!["c.scenario_id = ?".to_string()];
        let mut params = vec![SqlValue::Text(self.scenario_id.clone())];
        if let Some(source) = self.source.as_ref().filter(|value| *value != "all") {
            terms.push("COALESCE(NULLIF(c.play_source, ''), 'unknown') = ?".into());
            params.push(SqlValue::Text(source.clone()));
        }
        if let Some(revision) = &self.revision {
            terms.push("c.scenario_revision = ?".into());
            params.push(SqlValue::Text(revision.clone()));
        }
        if let Some(deterministic) = self.deterministic {
            terms.push("(c.deterministic <> 0) = ?".into());
            params.push(SqlValue::Integer(i64::from(deterministic)));
        }
        if let Some(campaign_id) = &self.campaign_id {
            terms.push("c.id = ?".into());
            params.push(SqlValue::Text(campaign_id.clone()));
        }
        (terms.join(" AND "), params)
    }
}

fn optional_text(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

impl Store {
    pub fn begin_read(&mut self) -> Result<(), String> {
        if self.conn.is_autocommit() {
            self.conn
                .execute_batch("BEGIN")
                .map_err(|err| err.to_string())?;
        }
        Ok(())
    }

    pub fn stats_run_summaries(
        &self,
        filter: &RunFilter,
        grid: bool,
        aggregates: bool,
    ) -> Result<Vec<Value>, String> {
        run_summaries(&self.conn, filter, grid, aggregates)
    }

    pub fn stats_pinned_documents(
        &self,
        filter: &RunFilter,
        first_only: bool,
    ) -> Result<Value, String> {
        pinned_documents(&self.conn, filter, first_only)
    }

    pub fn stats_versions(&self, filter: &RunFilter) -> Result<Vec<Value>, String> {
        versions(&self.conn, filter)
    }

    pub fn stats_event_types(&self, filter: &RunFilter) -> Result<Vec<String>, String> {
        event_types(&self.conn, filter)
    }

    pub fn stats_panel_events(
        &self,
        filter: &RunFilter,
        types: &[String],
        ordered: bool,
    ) -> Result<Vec<Value>, String> {
        panel_events(&self.conn, filter, types, ordered)
    }

    pub fn stats_choosers(&self, filter: &RunFilter) -> Result<Vec<Value>, String> {
        choosers(&self.conn, filter)
    }

    pub fn stats_check_counts(&self, filter: &RunFilter) -> Result<(i64, i64), String> {
        check_counts(&self.conn, filter)
    }

    pub fn stats_cohort_locations(&self, filter: &RunFilter) -> Result<Vec<Value>, String> {
        cohort_locations(&self.conn, filter)
    }

    pub fn stats_campaign_metadata(&self, campaign_id: &str) -> Result<Value, String> {
        campaign_metadata(&self.conn, campaign_id)
    }
}

fn run_summaries(
    conn: &Connection,
    filter: &RunFilter,
    grid: bool,
    aggregates: bool,
) -> Result<Vec<Value>, String> {
    let (where_sql, params) = filter.where_clause();
    let grid_ctes = if grid {
        ", actions AS (
            SELECT a.campaign_id, COUNT(*) AS count
            FROM cohort c JOIN action_log a ON a.campaign_id = c.id GROUP BY a.campaign_id
        ), rolls AS (
            SELECT r.campaign_id, COUNT(*) AS count
            FROM cohort c JOIN roll_log r ON r.campaign_id = c.id GROUP BY r.campaign_id
        )"
    } else {
        ""
    };
    let grid_columns = if grid {
        ", c.created_at, c.seed, COALESCE(a.count, 0) AS action_count,
          COALESCE(r.count, 0) AS roll_count"
    } else {
        ""
    };
    let grid_joins = if grid {
        "LEFT JOIN actions a ON a.campaign_id = c.id
         LEFT JOIN rolls r ON r.campaign_id = c.id"
    } else {
        ""
    };
    let aggregate_columns = if aggregates {
        ", c.objectives, c.ruleset"
    } else {
        ""
    };
    let sql = format!(
        "WITH cohort AS (
            SELECT c.rowid AS campaign_order, c.* FROM campaigns c WHERE {where_sql}
        ), events AS (
            SELECT e.campaign_id, COUNT(*) AS count, MAX(e.type = 'victory') AS victory,
                   MAX(e.type = 'death') AS death
            FROM cohort c JOIN event_log e ON e.campaign_id = c.id GROUP BY e.campaign_id
        ) {grid_ctes}
        SELECT c.id, c.status, c.play_source, c.scenario_revision, c.deterministic,
               c.current_location, c.updated_at, COALESCE(e.count, 0) AS event_count,
               e.victory, e.death {aggregate_columns} {grid_columns}
        FROM cohort c LEFT JOIN events e ON e.campaign_id = c.id {grid_joins}
        ORDER BY c.updated_at DESC, c.campaign_order"
    );
    query_maps(conn, &sql, &params)
}

fn pinned_documents(
    conn: &Connection,
    filter: &RunFilter,
    first_only: bool,
) -> Result<Value, String> {
    let (where_sql, params) = filter.where_clause();
    let sql = if first_only {
        format!(
            "SELECT v.revision, v.document
             FROM campaigns c JOIN scenario_versions v ON v.revision = c.scenario_revision
             WHERE {where_sql} ORDER BY c.updated_at DESC, c.rowid LIMIT 1"
        )
    } else {
        format!(
            "SELECT v.revision, v.document FROM (
                SELECT DISTINCT c.scenario_revision FROM campaigns c WHERE {where_sql}
             ) refs JOIN scenario_versions v ON v.revision = refs.scenario_revision"
        )
    };
    let mut stmt = conn.prepare(&sql).map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map(params_from_iter(params.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|err| err.to_string())?;
    let mut out = Map::new();
    for row in rows {
        let (revision, document) = row.map_err(|err| err.to_string())?;
        let parsed = serde_json::from_str(&document).unwrap_or(json!({}));
        out.insert(revision, parsed);
    }
    Ok(Value::Object(out))
}

fn versions(conn: &Connection, filter: &RunFilter) -> Result<Vec<Value>, String> {
    let scoped = RunFilter {
        revision: None,
        campaign_id: None,
        ..filter.clone()
    };
    let (where_sql, mut params) = scoped.where_clause();
    params.push(SqlValue::Text(filter.scenario_id.clone()));
    let sql = format!(
        "WITH plays AS (
            SELECT c.scenario_revision, COUNT(*) AS play_count,
                   SUM(CASE c.status WHEN 'won' THEN 1 WHEN 'lost' THEN 0
                       ELSE EXISTS (
                           SELECT 1 FROM event_log e
                           WHERE e.campaign_id = c.id AND e.type = 'victory'
                       ) END) AS wins
            FROM campaigns c WHERE {where_sql} AND c.scenario_revision IS NOT NULL
            GROUP BY c.scenario_revision
        )
        SELECT v.revision, v.scenario_id, v.captured_at, v.source,
               COALESCE(p.play_count, 0) AS play_count, p.wins
        FROM scenario_versions v LEFT JOIN plays p ON p.scenario_revision = v.revision
        WHERE v.scenario_id = ? ORDER BY v.captured_at DESC, v.rowid"
    );
    query_maps(conn, &sql, &params)
}

fn event_types(conn: &Connection, filter: &RunFilter) -> Result<Vec<String>, String> {
    let (where_sql, params) = filter.where_clause();
    let sql = format!(
        "SELECT DISTINCT e.type FROM campaigns c JOIN event_log e ON e.campaign_id = c.id
         WHERE {where_sql}"
    );
    let mut stmt = conn.prepare(&sql).map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map(params_from_iter(params.iter()), |row| {
            row.get::<_, String>(0)
        })
        .map_err(|err| err.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|err| err.to_string())?);
    }
    Ok(out)
}

fn panel_events(
    conn: &Connection,
    filter: &RunFilter,
    types: &[String],
    ordered: bool,
) -> Result<Vec<Value>, String> {
    if types.is_empty() {
        return Ok(Vec::new());
    }
    let (where_sql, mut params) = filter.where_clause();
    let marks = types.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    for kind in types {
        params.push(SqlValue::Text(kind.clone()));
    }
    let order = if ordered {
        "ORDER BY c.updated_at DESC, c.rowid, e.rowid"
    } else {
        ""
    };
    let sql = format!(
        "SELECT e.campaign_id, e.type, e.payload
         FROM campaigns c JOIN event_log e ON e.campaign_id = c.id
         WHERE {where_sql} AND e.type IN ({marks}) {order}"
    );
    query_maps(conn, &sql, &params)
}

fn choosers(conn: &Connection, filter: &RunFilter) -> Result<Vec<Value>, String> {
    let (where_sql, params) = filter.where_clause();
    let sql = format!(
        "SELECT a.chooser, COUNT(*) AS count
         FROM campaigns c JOIN action_log a ON a.campaign_id = c.id
         WHERE {where_sql} AND a.chooser <> '' GROUP BY a.chooser"
    );
    query_maps(conn, &sql, &params)
}

fn check_counts(conn: &Connection, filter: &RunFilter) -> Result<(i64, i64), String> {
    let (where_sql, params) = filter.where_clause();
    let sql = format!(
        "SELECT COUNT(CASE WHEN LOWER(r.outcome) IN
                         ('success', 'hit', 'pass', 'regular', 'hard', 'extreme') THEN 1 END),
                COUNT(CASE WHEN LOWER(r.outcome) IN ('fail', 'failure', 'miss') THEN 1 END)
         FROM campaigns c JOIN roll_log r ON r.campaign_id = c.id WHERE {where_sql}"
    );
    conn.query_row(&sql, params_from_iter(params.iter()), |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
    })
    .map_err(|err| err.to_string())
}

fn cohort_locations(conn: &Connection, filter: &RunFilter) -> Result<Vec<Value>, String> {
    let (where_sql, params) = filter.where_clause();
    let sql = format!("SELECT c.id, c.current_location FROM campaigns c WHERE {where_sql}");
    query_maps(conn, &sql, &params)
}

fn campaign_metadata(conn: &Connection, campaign_id: &str) -> Result<Value, String> {
    let rows = query_maps(
        conn,
        "SELECT id, scenario_id, ruleset, status, created_at, updated_at, current_location,
                objectives, play_source, scenario_revision, seed, deterministic
         FROM campaigns WHERE id = ?",
        &[SqlValue::Text(campaign_id.to_string())],
    )?;
    rows.into_iter()
        .next()
        .ok_or_else(|| format!("No campaign {campaign_id:?}"))
}

fn query_maps(conn: &Connection, sql: &str, params: &[SqlValue]) -> Result<Vec<Value>, String> {
    let mut stmt = conn.prepare(sql).map_err(|err| err.to_string())?;
    let names: Vec<String> = stmt.column_names().map(str::to_string).collect();
    let rows = stmt
        .query_map(params_from_iter(params.iter()), |row| {
            let mut map = Map::new();
            for (index, name) in names.iter().enumerate() {
                map.insert(name.clone(), sql_to_json(row, index)?);
            }
            Ok(Value::Object(map))
        })
        .map_err(|err| err.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|err| err.to_string())?);
    }
    Ok(out)
}

/// Dashboard, list, versions, dossier, replay, and batch for Studio Stats.
pub fn query(db: &str, root: &str, args: &[String]) -> Result<Option<Value>, String> {
    let cmd = flag(args, "--cmd").unwrap_or("");
    if !matches!(
        cmd,
        "dashboard" | "list" | "versions" | "manifest" | "dossier" | "replay" | "batch"
    ) {
        return Ok(None);
    }
    let catalog = catalog_games(db, args, root);
    let db = catalog.as_deref().unwrap_or(db);
    let path = if Path::new(db).is_file() || cmd == "batch" {
        db
    } else {
        ":memory:"
    };
    let mut store = Store::open(path)?;
    if cmd == "batch" {
        return batch_playtests(store, db, root, args).map(Some);
    }
    store.begin_read()?;
    let result = if cmd == "replay" {
        replay_campaign(&store, db, args)
    } else {
        run_query(&store, root, args, cmd)
    };
    let _ = store.conn.execute_batch("ROLLBACK");
    result.map(Some)
}

/// The file that holds catalogue games, when it has the game or the scenario
/// that is asked for. The native host keeps those games beside its own file.
fn catalog_games(db: &str, args: &[String], root: &str) -> Option<String> {
    let beside = crate::catalog_worker::catalog_database(db);
    if !Path::new(&beside).is_file() {
        return None;
    }
    let store = Store::open(&beside).ok()?;
    let held = |column: &str, id: &str| {
        let sql = format!("SELECT COUNT(*) FROM campaigns WHERE {column} = ?1");
        let count = store.conn.query_row(&sql, [id], |row| row.get::<_, i64>(0));
        count.is_ok_and(|count| count > 0)
    };
    let scenario = flag(args, "--scenario-id").map(str::to_string).or_else(|| {
        let doc = scenario_document(flag(args, "--scenario")?).ok()?;
        doc["id"].as_str().map(str::to_string)
    });
    let found = match (flag(args, "--campaign"), scenario) {
        (Some(campaign), _) => held("id", campaign),
        (None, Some(id)) => {
            held("scenario_id", &id)
                || scenario_path(args, root)
                    .is_some_and(|path| play_document(&path, &Value::Null).is_none())
        }
        (None, None) => false,
    };
    found.then_some(beside)
}

fn scenario_path(args: &[String], root: &str) -> Option<String> {
    flag(args, "--scenario")
        .map(str::to_string)
        .or_else(|| find_scenario(root, flag(args, "--scenario-id")?))
}

/// The procedures a scenario plays: its own, or the ones its ruleset holds.
fn play_document(path: &str, doc: &Value) -> Option<Value> {
    let runs = |document: &Value| {
        document["procedures"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty())
    };
    if runs(&doc["procedures"]) {
        return Some(doc["procedures"].clone());
    }
    let campaign = crate::scenario_seed::campaign_from_scenario(Path::new(path), "table").ok()?;
    Some(campaign["document"].clone()).filter(runs)
}

fn run_query(store: &Store, root: &str, args: &[String], cmd: &str) -> Result<Value, String> {
    let scenario_path = scenario_path(args, root);
    let doc = scenario_path
        .as_deref()
        .and_then(|path| scenario_document(path).ok())
        .unwrap_or(json!({}));
    let scenario_id = flag(args, "--scenario-id")
        .map(str::to_string)
        .or_else(|| doc.get("id").and_then(Value::as_str).map(str::to_string))
        .ok_or("--scenario-id or --scenario required")?;
    if cmd == "manifest" {
        return Ok(feature_manifest(&doc, &[]));
    }
    if cmd == "versions" {
        return Ok(json!(store.stats_versions(&RunFilter {
            scenario_id,
            ..RunFilter::default()
        })?));
    }
    let source = flag(args, "--source").filter(|value| *value != "all");
    let revision = flag(args, "--revision");
    let deterministic = match flag(args, "--dice").unwrap_or("all") {
        "det" => Some(true),
        "live" => Some(false),
        _ => None,
    };
    let filter = RunFilter {
        scenario_id: scenario_id.clone(),
        source: source.map(str::to_string),
        revision: revision.map(str::to_string),
        deterministic,
        campaign_id: flag(args, "--campaign").map(str::to_string),
    };
    if cmd == "list" {
        let list_filter = RunFilter {
            campaign_id: None,
            ..filter
        };
        let rows = store.stats_run_summaries(&list_filter, true, false)?;
        let pins = store.stats_pinned_documents(&list_filter, false)?;
        return Ok(json!(grid_rows(&scenario_id, &rows, &pins)));
    }
    if cmd == "dossier" {
        return dossier(
            store,
            &scenario_id,
            &doc,
            &filter,
            args.iter().any(|arg| arg == "--no-compare"),
        );
    }
    let live_revision = if doc.as_object().is_some_and(|map| !map.is_empty()) {
        Store::content_revision(&doc).ok()
    } else {
        None
    };
    dashboard(
        store,
        &scenario_id,
        &doc,
        &filter,
        args.iter().any(|arg| arg == "--omit-playthroughs"),
        live_revision.as_deref(),
    )
}

fn dashboard(
    store: &Store,
    scenario_id: &str,
    doc: &Value,
    filter: &RunFilter,
    omit_playthroughs: bool,
    live_revision: Option<&str>,
) -> Result<Value, String> {
    let cohort = RunFilter {
        campaign_id: None,
        ..filter.clone()
    };
    let mut scope = filter.clone();
    let cohort_rows = if omit_playthroughs {
        Vec::new()
    } else {
        store.stats_run_summaries(&cohort, true, true)?
    };
    let mut rows = if omit_playthroughs {
        store.stats_run_summaries(&scope, false, true)?
    } else if let Some(campaign_id) = filter.campaign_id.as_deref() {
        cohort_rows
            .iter()
            .filter(|row| row.get("id").and_then(Value::as_str) == Some(campaign_id))
            .cloned()
            .collect()
    } else {
        cohort_rows.clone()
    };
    if filter.campaign_id.is_some() && rows.is_empty() {
        scope.campaign_id = None;
        rows = if omit_playthroughs {
            store.stats_run_summaries(&scope, false, true)?
        } else {
            cohort_rows.clone()
        };
    }
    let grid_rows_source = if omit_playthroughs {
        &rows
    } else {
        &cohort_rows
    };
    let pins = if grid_rows_source.is_empty() && rows.is_empty() {
        json!({})
    } else if omit_playthroughs {
        store.stats_pinned_documents(&scope, true)?
    } else {
        store.stats_pinned_documents(&cohort, false)?
    };
    let observed = if rows.is_empty() {
        Vec::new()
    } else {
        store.stats_event_types(&scope)?
    };
    let manifest = feature_manifest(doc, &observed);
    let panels = manifest["panels"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| row.as_str().map(str::to_string))
        .collect::<Vec<_>>();
    let n = rows.len() as i64;
    let mut outcomes = Map::new();
    let mut by_source = Map::new();
    let mut event_counts = Vec::new();
    let mut reached: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut examined: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut completed: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut stuck_attempts: BTreeMap<String, i64> = BTreeMap::new();
    for row in &rows {
        let outcome = outcome_of(row);
        bump(&mut outcomes, &outcome);
        bump(
            &mut by_source,
            row.get("play_source")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .unwrap_or("unknown"),
        );
        event_counts.push(row.get("event_count").and_then(Value::as_i64).unwrap_or(0));
        if let (Some(place), Some(id)) = (
            row.get("current_location").and_then(Value::as_str),
            row.get("id").and_then(Value::as_str),
        ) {
            push_id(&mut reached, place, id);
        }
        if let Ok(objectives) = serde_json::from_str::<Value>(
            row.get("objectives")
                .and_then(Value::as_str)
                .unwrap_or("{}"),
        ) {
            if let Some(map) = objectives.as_object() {
                for (name, state) in map {
                    let status = state.get("status").and_then(Value::as_str).unwrap_or("");
                    if matches!(status, "complete" | "won" | "done") {
                        if let Some(id) = row.get("id").and_then(Value::as_str) {
                            push_id(&mut completed, name, id);
                        }
                    }
                }
            }
        }
    }
    event_counts.sort();
    let mut types = vec!["blocked".to_string()];
    if panels
        .iter()
        .any(|panel| panel == "routes" || panel == "discoveries")
    {
        types.extend(["move".into(), "arrive".into()]);
    }
    if panels.iter().any(|panel| panel == "discoveries") {
        types.push("examine".into());
    }
    if panels.iter().any(|panel| panel == "objectives") {
        types.push("objective".into());
    }
    types.retain(|kind| observed.iter().any(|seen| seen == kind));
    if !types.is_empty() {
        for event in
            store.stats_panel_events(&scope, &types, types.iter().any(|kind| kind == "blocked"))?
        {
            let cid = event
                .get("campaign_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
            let payload: Value =
                serde_json::from_str(event.get("payload").and_then(Value::as_str).unwrap_or("{}"))
                    .unwrap_or(json!({}));
            match kind {
                "move" | "arrive" => {
                    if let Some(to) = payload.get("to").and_then(Value::as_str) {
                        push_id(&mut reached, to, cid);
                    }
                    if let Some(location) = payload.get("location").and_then(Value::as_str) {
                        push_id(&mut reached, location, cid);
                    }
                }
                "examine" => {
                    if let Some(feature) = payload.get("feature").and_then(Value::as_str) {
                        push_id(&mut examined, feature, cid);
                    }
                }
                "objective" => {
                    if let Some(name) = payload.get("name").and_then(Value::as_str) {
                        let status = payload.get("status").and_then(Value::as_str).unwrap_or("");
                        if matches!(status, "complete" | "won" | "done") {
                            push_id(&mut completed, name, cid);
                        }
                    }
                }
                "blocked" => {
                    let key = format!(
                        "{}|{}",
                        payload
                            .get("kind")
                            .and_then(Value::as_str)
                            .unwrap_or("blocked"),
                        payload
                            .get("reason")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .chars()
                            .take(80)
                            .collect::<String>()
                    );
                    *stuck_attempts.entry(key).or_insert(0) += 1;
                }
                _ => {}
            }
        }
    }
    let won = outcomes.get("won").and_then(Value::as_i64).unwrap_or(0);
    let lost = outcomes.get("lost").and_then(Value::as_i64).unwrap_or(0);
    let incomplete = outcomes
        .get("incomplete")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        + outcomes.get("active").and_then(Value::as_i64).unwrap_or(0);
    let deterministic = rows
        .iter()
        .filter(|row| truthy(row.get("deterministic")))
        .count() as i64;
    let (check_pass, check_fail) = if rows.is_empty() {
        (0, 0)
    } else {
        store.stats_check_counts(&scope)?
    };
    let chooser = chooser(store, &scope, rows.is_empty())?;
    let mut manifest = manifest;
    if chooser.as_object().is_some_and(|map| !map.is_empty()) {
        if let Some(panels) = manifest.get_mut("panels").and_then(Value::as_array_mut) {
            if !panels.iter().any(|panel| panel.as_str() == Some("chooser")) {
                panels.push(json!("chooser"));
                panels.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
            }
        }
    }
    let empty = if omit_playthroughs {
        rows.is_empty()
    } else {
        cohort_rows.is_empty()
    };
    let mut payload = json!({
        "scenario_id": scenario_id,
        "manifest": manifest,
        "filter": {
            "source": filter.source.clone().unwrap_or_else(|| "all".into()),
            "revision": filter.revision,
            "deterministic": filter.deterministic,
            "campaign": scope.campaign_id,
        },
        "kpi": {
            "runs": n,
            "win_rate": pct(won, n),
            "loss_rate": pct(lost, n),
            "incomplete_rate": pct(incomplete, n),
            "median_events": percentile(&event_counts, 0.5),
            "p90_events": percentile(&event_counts, 0.9),
            "deterministic_pct": pct(deterministic, n),
        },
        "outcomes": outcomes,
        "outcomes_by_source": by_source,
        "routes": routes(doc, n, &reached),
        "stuck": stuck(stuck_attempts, n),
        "versions": dashboard_versions(store, &cohort, live_revision)?,
        "discoveries": discoveries(doc, n, &reached, &examined),
        "objectives": objectives(doc, n, &completed),
        "checks": {
            "pass": check_pass,
            "fail": check_fail,
            "pass_rate": pct(check_pass, check_pass + check_fail),
        },
        "chooser": chooser,
        "empty": empty,
        "focused": scope.campaign_id.is_some(),
    });
    if !omit_playthroughs {
        payload["playthroughs"] = json!(grid_rows(scenario_id, &cohort_rows, &pins));
    }
    Ok(payload)
}

fn dashboard_versions(
    store: &Store,
    cohort: &RunFilter,
    live_revision: Option<&str>,
) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for row in store.stats_versions(cohort)? {
        let revision = row.get("revision").and_then(Value::as_str).unwrap_or("");
        let wins = row.get("wins").and_then(Value::as_i64).unwrap_or(0);
        let n = row.get("play_count").and_then(Value::as_i64).unwrap_or(0);
        let mut version = row.clone();
        if let Some(map) = version.as_object_mut() {
            map.remove("wins");
            map.insert(
                "revision_short".into(),
                json!(revision.chars().take(8).collect::<String>()),
            );
            map.insert("win_rate".into(), json!(pct(wins, n)));
            map.insert(
                "is_live".into(),
                json!(live_revision.is_some_and(|live| live == revision)),
            );
        }
        out.push(version);
    }
    Ok(out)
}

fn dossier(
    store: &Store,
    scenario_id: &str,
    doc: &Value,
    filter: &RunFilter,
    no_compare: bool,
) -> Result<Value, String> {
    let campaign_id = filter.campaign_id.as_deref().ok_or("--campaign required")?;
    let meta = store.stats_campaign_metadata(campaign_id)?;
    if meta.get("scenario_id").and_then(Value::as_str) != Some(scenario_id) {
        return Err(format!(
            "Campaign {campaign_id:?} is not in scenario {scenario_id:?}"
        ));
    }
    let events = store.event_rows(campaign_id)?;
    let rolls = store.roll_rows(campaign_id)?;
    let actions = store.load_action_log(campaign_id)?;
    let revision = meta
        .get("scenario_revision")
        .and_then(Value::as_str)
        .unwrap_or("");
    let pin = if revision.is_empty() {
        None
    } else {
        store.load_scenario_version(revision)?
    };
    let pinned = pin
        .as_ref()
        .and_then(|row| row.get("document"))
        .cloned()
        .unwrap_or(json!({}));
    let observed: Vec<String> = events
        .iter()
        .filter_map(|event| {
            event
                .get("type")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    let manifest = feature_manifest(&pinned, &observed);
    let names = location_names(if pinned.as_object().is_some_and(|map| !map.is_empty()) {
        &pinned
    } else {
        doc
    });
    let mut path = Vec::new();
    for event in &events {
        let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
        if kind != "move" && kind != "arrive" {
            continue;
        }
        let payload = event.get("payload").cloned().unwrap_or(json!({}));
        let to = payload
            .get("to")
            .and_then(Value::as_str)
            .or_else(|| payload.get("location").and_then(Value::as_str));
        if let Some(place) = to {
            path.push(json!({
                "id": place,
                "name": names.get(place).cloned().unwrap_or_else(|| place.to_string()),
                "ts": event.get("ts"),
            }));
        }
    }
    let blocked: Vec<Value> = events
        .iter()
        .filter(|event| event.get("type").and_then(Value::as_str) == Some("blocked"))
        .cloned()
        .collect();
    let mut timeline = Vec::new();
    for event in &events {
        timeline.push(json!({
            "kind": "event",
            "type": event.get("type"),
            "ts": event.get("ts"),
            "payload": event.get("payload"),
        }));
    }
    for roll in &rolls {
        timeline.push(json!({
            "kind": "roll",
            "type": "roll",
            "ts": roll.get("ts"),
            "payload": {
                "actor": roll.get("actor"),
                "formula": roll.get("formula"),
                "total": roll.get("total"),
                "purpose": roll.get("purpose"),
                "outcome": roll.get("outcome"),
                "dice": roll.get("dice"),
            },
        }));
    }
    timeline.sort_by(|a, b| {
        a.get("ts")
            .and_then(Value::as_str)
            .unwrap_or("")
            .cmp(b.get("ts").and_then(Value::as_str).unwrap_or(""))
    });
    let mut chooser = Map::new();
    for action in &actions {
        if let Some(name) = action
            .get("chooser")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
        {
            bump(&mut chooser, name);
        }
    }
    let det = truthy(meta.get("deterministic"));
    let seed = meta.get("seed").cloned().unwrap_or(Value::Null);
    let replayable = det && !seed.is_null() && pin.is_some() && !actions.is_empty();
    let status = meta.get("status").and_then(Value::as_str).unwrap_or("");
    let victory = observed.iter().any(|kind| kind == "victory");
    let death = observed.iter().any(|kind| kind == "death");
    let location = meta
        .get("current_location")
        .and_then(Value::as_str)
        .unwrap_or("");
    let objectives = meta
        .get("objectives")
        .and_then(Value::as_str)
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .unwrap_or_else(|| meta.get("objectives").cloned().unwrap_or(json!({})));
    let mut compare = json!([]);
    if !no_compare && !path.is_empty() {
        let routes = cohort_route_rates(store, filter, doc)?;
        let reached: Vec<&str> = path
            .iter()
            .filter_map(|row| row.get("id").and_then(Value::as_str))
            .collect();
        compare = json!(routes
            .into_iter()
            .filter(|route| {
                route
                    .get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| reached.contains(&id))
            })
            .map(|route| {
                json!({
                    "panel": "routes",
                    "id": route.get("id"),
                    "name": route.get("name"),
                    "cohort_rate": route.get("rate"),
                    "note": format!(
                        "reached {} — {}% of filtered runs",
                        route.get("name").and_then(Value::as_str).unwrap_or(""),
                        route.get("rate").and_then(Value::as_f64).unwrap_or(0.0)
                    ),
                })
            })
            .collect::<Vec<_>>());
    }
    Ok(json!({
        "header": {
            "id": campaign_id,
            "outcome": outcome_of(&json!({"status": status, "victory": victory, "death": death})),
            "status": status,
            "play_source": meta.get("play_source").and_then(Value::as_str).filter(|text| !text.is_empty()).unwrap_or("unknown"),
            "deterministic": det,
            "seed": seed,
            "scenario_revision": revision,
            "revision_short": revision.chars().take(8).collect::<String>(),
            "created_at": meta.get("created_at"),
            "updated_at": meta.get("updated_at"),
            "last_location": location,
            "last_location_name": names.get(location).cloned().unwrap_or_else(|| location.to_string()),
            "replayable": replayable,
        },
        "manifest": manifest,
        "path": path,
        "timeline": timeline,
        "blocked": blocked,
        "rolls": rolls,
        "actions": actions,
        "objectives": objectives,
        "chooser": chooser,
        "compare": compare,
        "edited_since": false,
    }))
}

fn cohort_route_rates(
    store: &Store,
    filter: &RunFilter,
    doc: &Value,
) -> Result<Vec<Value>, String> {
    let scope = RunFilter {
        campaign_id: None,
        ..filter.clone()
    };
    let locations = store.stats_cohort_locations(&scope)?;
    let n = locations.len() as i64;
    let mut reached: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in &locations {
        if let (Some(place), Some(id)) = (
            row.get("current_location").and_then(Value::as_str),
            row.get("id").and_then(Value::as_str),
        ) {
            push_id(&mut reached, place, id);
        }
    }
    if n > 0 {
        for event in store.stats_panel_events(&scope, &["move".into(), "arrive".into()], false)? {
            let cid = event
                .get("campaign_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let payload: Value =
                serde_json::from_str(event.get("payload").and_then(Value::as_str).unwrap_or("{}"))
                    .unwrap_or(json!({}));
            for key in ["to", "location"] {
                if let Some(place) = payload.get(key).and_then(Value::as_str) {
                    push_id(&mut reached, place, cid);
                }
            }
        }
    }
    Ok(routes(doc, n, &reached))
}

pub(crate) fn feature_manifest(doc: &Value, observed: &[String]) -> Value {
    let mut panels = vec!["checks", "kpi", "outcomes_by_source", "stuck", "versions"];
    let places = doc.get("locations").and_then(Value::as_array);
    if places.is_some_and(|rows| !rows.is_empty()) {
        panels.push("routes");
    }
    if doc
        .get("objectives")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty())
    {
        panels.push("objectives");
    }
    let mut discoveries = doc.get("facts").is_some()
        || doc.get("journal").is_some()
        || doc.get("journal_file").is_some()
        || doc.get("items").is_some();
    let mut climate = false;
    let mut clocks = false;
    let mut combat = doc
        .get("encounters")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty());
    let mut sanity = false;
    for loc in places.into_iter().flatten() {
        if loc.get("features").is_some() || loc.get("items").is_some() {
            discoveries = true;
        }
        if loc.get("environment").is_some() {
            climate = true;
        }
        if loc.get("clock").is_some() || loc.get("clocks").is_some() {
            clocks = true;
        }
        for feat in loc
            .get("features")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if feat.get("clock").is_some() || feat.get("clocks").is_some() {
                clocks = true;
            }
        }
    }
    for item in doc
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        discoveries = true;
        if item.get("light").is_some() {
            climate = true;
        }
    }
    for enemy in doc
        .get("enemies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if enemy.get("hp").is_some()
            || enemy.get("attack_table").is_some()
            || enemy.get("to_hit").is_some()
        {
            combat = true;
        }
        if enemy.get("clocks").is_some() {
            clocks = true;
        }
    }
    for member in doc
        .get("party")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if member.get("dice").is_some() {
            panels.push("pool_faces");
        }
        if member.get("aspects").is_some() || member.get("stunts").is_some() {
            panels.push("aspects");
        }
        if member.get("attention").is_some() || member.get("refresh_attention").is_some() {
            panels.push("attention");
        }
        if member.get("sanity").is_some() || member.get("max_sanity").is_some() {
            sanity = true;
        }
    }
    if discoveries {
        panels.push("discoveries");
    }
    if combat
        || observed.iter().any(|kind| {
            matches!(
                kind.as_str(),
                "attack_pending" | "strike" | "enemy_attack" | "damage" | "victory" | "rout"
            )
        })
    {
        panels.push("combat");
    }
    if climate
        || observed
            .iter()
            .any(|kind| matches!(kind.as_str(), "climate" | "lit_heal" | "remain"))
    {
        panels.push("climate");
    }
    if clocks {
        panels.push("clocks");
    }
    if sanity
        || observed
            .iter()
            .any(|kind| matches!(kind.as_str(), "sanity" | "omen" | "cure"))
    {
        panels.push("sanity");
    }
    if observed.iter().any(|kind| kind == "reaction") {
        panels.push("reactions");
    }
    panels.sort();
    panels.dedup();
    json!({
        "panels": panels,
        "labels": {},
        "sheet": "",
        "family": doc.get("ruleset").cloned().unwrap_or(json!("")),
        "ruleset": doc.get("ruleset").cloned().unwrap_or(json!("")),
        "event_clusters": {},
        "roll_format": "generic",
    })
}

fn grid_rows(scenario_id: &str, rows: &[Value], pins: &Value) -> Vec<Value> {
    rows.iter()
        .map(|row| {
            let revision = row.get("scenario_revision").and_then(Value::as_str).unwrap_or("");
            let location = row.get("current_location").and_then(Value::as_str).unwrap_or("");
            let names = pins
                .get(revision)
                .map(location_names)
                .unwrap_or_default();
            json!({
                "id": row.get("id"),
                "scenario_id": scenario_id,
                "status": row.get("status"),
                "outcome": outcome_of(row),
                "play_source": row.get("play_source").and_then(Value::as_str).filter(|text| !text.is_empty()).unwrap_or("unknown"),
                "scenario_revision": revision,
                "revision_short": revision.chars().take(8).collect::<String>(),
                "seed": row.get("seed"),
                "deterministic": truthy(row.get("deterministic")),
                "replayable": truthy(row.get("deterministic"))
                    && row.get("seed").is_some_and(|seed| !seed.is_null())
                    && pins.get(revision).is_some()
                    && row.get("action_count").and_then(Value::as_i64).unwrap_or(0) > 0,
                "created_at": row.get("created_at"),
                "updated_at": row.get("updated_at"),
                "last_location": location,
                "last_location_name": names.get(location).cloned().unwrap_or_else(|| location.to_string()),
                "event_count": row.get("event_count"),
                "action_count": row.get("action_count"),
                "roll_count": row.get("roll_count"),
            })
        })
        .collect()
}

fn location_names(doc: &Value) -> BTreeMap<String, String> {
    let mut names = BTreeMap::new();
    for loc in doc
        .get("locations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(id) = loc.get("id").and_then(Value::as_str) {
            names.insert(
                id.to_string(),
                loc.get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(id)
                    .to_string(),
            );
        }
    }
    names
}

fn routes(doc: &Value, n: i64, reached: &BTreeMap<String, Vec<String>>) -> Vec<Value> {
    let start = doc
        .get("starting_location")
        .and_then(Value::as_str)
        .unwrap_or("");
    location_names(doc)
        .into_iter()
        .map(|(id, name)| {
            let count = if id == start {
                n
            } else {
                reached.get(&id).map(|rows| rows.len() as i64).unwrap_or(0)
            };
            json!({"id": id, "name": name, "reached": count, "total": n, "rate": pct(count, n)})
        })
        .collect()
}

fn discoveries(
    doc: &Value,
    n: i64,
    reached: &BTreeMap<String, Vec<String>>,
    examined: &BTreeMap<String, Vec<String>>,
) -> Vec<Value> {
    let start = doc
        .get("starting_location")
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut out = Vec::new();
    for loc in doc
        .get("locations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let place = loc.get("id").and_then(Value::as_str).unwrap_or("");
        let reached_place = reached.get(place).cloned().unwrap_or_default();
        let denom = if place == start {
            n
        } else {
            reached_place.len() as i64
        };
        for feat in loc
            .get("features")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(id) = feat.get("id").and_then(Value::as_str) else {
                continue;
            };
            let found_ids = examined.get(id).cloned().unwrap_or_default();
            let found = if place == start {
                found_ids.len() as i64
            } else {
                found_ids
                    .iter()
                    .filter(|cid| reached_place.iter().any(|seen| seen == *cid))
                    .count() as i64
            };
            out.push(json!({
                "id": id,
                "name": feat.get("name").and_then(Value::as_str).unwrap_or(id),
                "place": place,
                "found": found,
                "denom": denom,
                "rate": pct(found, denom),
            }));
        }
    }
    out
}

fn objectives(doc: &Value, n: i64, completed: &BTreeMap<String, Vec<String>>) -> Vec<Value> {
    doc.get("objectives")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|obj| {
            let name = obj
                .get("name")
                .or_else(|| obj.get("id"))
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())?;
            let done = completed
                .get(name)
                .map(|rows| rows.len() as i64)
                .unwrap_or(0);
            Some(json!({"name": name, "complete": done, "total": n, "rate": pct(done, n)}))
        })
        .collect()
}

fn stuck(attempts: BTreeMap<String, i64>, n: i64) -> Vec<Value> {
    let mut rows: Vec<_> = attempts.into_iter().collect();
    rows.sort_by_key(|a| std::cmp::Reverse(a.1));
    rows.into_iter()
        .take(12)
        .map(|(key, count)| {
            let (kind, reason) = key.split_once('|').unwrap_or((key.as_str(), ""));
            json!({"kind": kind, "reason": reason, "count": count, "rate": pct(count, n)})
        })
        .collect()
}

fn chooser(store: &Store, filter: &RunFilter, empty: bool) -> Result<Value, String> {
    if empty {
        return Ok(json!({}));
    }
    let mut out = Map::new();
    for row in store.stats_choosers(filter)? {
        if let Some(name) = row.get("chooser").and_then(Value::as_str) {
            out.insert(
                name.to_string(),
                row.get("count").cloned().unwrap_or(json!(0)),
            );
        }
    }
    Ok(Value::Object(out))
}

fn outcome_of(row: &Value) -> String {
    let status = row.get("status").and_then(Value::as_str).unwrap_or("");
    if status == "won" || status == "lost" {
        return status.to_string();
    }
    if truthy(row.get("victory")) {
        return "won".into();
    }
    if truthy(row.get("death")) {
        return "lost".into();
    }
    if status.is_empty() || status == "active" {
        "incomplete".into()
    } else {
        status.to_string()
    }
}

fn scenario_document(path: &str) -> Result<Value, String> {
    let report: Value = serde_json::from_str(&crate::content::import_scenario_file(path))
        .map_err(|err| err.to_string())?;
    if report.get("ok") != Some(&json!(true)) {
        return Err("could not read the scenario".into());
    }
    report
        .get("document")
        .cloned()
        .ok_or_else(|| "could not read the scenario".into())
}

fn find_scenario(root: &str, id: &str) -> Option<String> {
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
        if ext != "yaml" && ext != "yml" {
            continue;
        }
        if let Ok(doc) = scenario_document(path.to_str()?) {
            if doc.get("id").and_then(Value::as_str) == Some(id) {
                return path.to_str().map(str::to_string);
            }
        }
    }
    None
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].as_str())
}

fn bump(map: &mut Map<String, Value>, key: &str) {
    let next = map.get(key).and_then(Value::as_i64).unwrap_or(0) + 1;
    map.insert(key.to_string(), json!(next));
}

fn push_id(map: &mut BTreeMap<String, Vec<String>>, key: &str, id: &str) {
    let rows = map.entry(key.to_string()).or_default();
    if !rows.iter().any(|seen| seen == id) {
        rows.push(id.to_string());
    }
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0) != 0,
        _ => false,
    }
}

fn pct(num: i64, n: i64) -> f64 {
    if n == 0 {
        0.0
    } else {
        ((1000.0 * num as f64 / n as f64).round()) / 10.0
    }
}

fn percentile(vals: &[i64], p: f64) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    if vals.len() == 1 {
        return vals[0] as f64;
    }
    let k = (vals.len() - 1) as f64 * p;
    let f = k.floor() as usize;
    let c = (f + 1).min(vals.len() - 1);
    ((vals[f] as f64 + (vals[c] as f64 - vals[f] as f64) * (k - f as f64)) * 10.0).round() / 10.0
}

fn sql_to_json(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Value> {
    match row.get_ref(index)? {
        rusqlite::types::ValueRef::Null => Ok(Value::Null),
        rusqlite::types::ValueRef::Integer(value) => Ok(json!(value)),
        rusqlite::types::ValueRef::Real(value) => Ok(json!(value)),
        rusqlite::types::ValueRef::Text(value) => {
            Ok(Value::String(String::from_utf8_lossy(value).into_owned()))
        }
        rusqlite::types::ValueRef::Blob(value) => Ok(Value::String(format!("{value:?}"))),
    }
}

fn replay_campaign(store: &Store, db: &str, args: &[String]) -> Result<Value, String> {
    let campaign_id = flag(args, "--campaign").ok_or("--campaign required")?;
    let meta = campaign_metadata(&store.conn, campaign_id)?;
    let campaign = store.load_campaign(campaign_id)?;
    let det = truthy(meta.get("deterministic"));
    let seed = meta.get("seed").cloned().unwrap_or(Value::Null);
    if !det || seed.is_null() {
        return Ok(json!({
            "ok": false,
            "reason": "non_deterministic",
            "message": "Live dice — not deterministically replayable",
        }));
    }
    let revision = meta
        .get("scenario_revision")
        .and_then(Value::as_str)
        .unwrap_or("");
    let pin = if revision.is_empty() {
        None
    } else {
        store.load_scenario_version(revision)?
    };
    if pin.is_none() {
        return Ok(json!({
            "ok": false,
            "reason": "missing_version",
            "message": "Pinned scenario version is missing",
        }));
    }
    let actions = store.load_action_log(campaign_id)?;
    if actions.is_empty() {
        return Ok(json!({
            "ok": false,
            "reason": "empty_action_log",
            "message": "No action log to replay",
        }));
    }
    let document = pin
        .as_ref()
        .and_then(|row| row.get("document"))
        .cloned()
        .unwrap_or(json!({}));
    let procedure = procedure_document(&campaign, &document);
    if let Some(document) = procedure {
        return replay_procedure(&campaign, &meta, &document, &actions, seed.as_i64());
    }
    match playtest::replay(store, campaign_id, &document, &actions) {
        Ok(verdict) => return Ok(verdict),
        Err(Stop::Failed(why)) => {
            return Ok(json!({
                "ok": false,
                "reason": "catalog_engine_unavailable",
                "message": why,
            }))
        }
        // A save from before its rules were pinned.
        Err(Stop::Elsewhere(_)) => {}
    }
    let scenario = meta["scenario_id"].as_str().unwrap_or("");
    let command = [
        "--cmd",
        "replay",
        "--scenario-id",
        scenario,
        "--campaign",
        campaign_id,
    ];
    let played = crate::catalog_worker::stats(db, &command.map(String::from));
    Ok(played.unwrap_or_else(|message| {
        json!({
            "ok": false,
            "reason": "catalog_engine_unavailable",
            "message": message,
        })
    }))
}

fn procedure_document(campaign: &crate::store::CampaignRecord, scenario: &Value) -> Option<Value> {
    if let Some(document) = campaign
        .runtime
        .as_ref()
        .and_then(|runtime| runtime.get("document"))
        .filter(|document| document.get("procedures").is_some())
    {
        return Some(document.clone());
    }
    if campaign
        .runtime
        .as_ref()
        .and_then(|runtime| runtime.get("kind"))
        .and_then(Value::as_str)
        == Some("procedures")
    {
        return campaign
            .runtime
            .as_ref()
            .and_then(|runtime| runtime.get("document"))
            .cloned();
    }
    scenario
        .get("procedures")
        .filter(|document| document.get("procedures").is_some())
        .cloned()
}

fn replay_procedure(
    campaign: &crate::store::CampaignRecord,
    meta: &Value,
    document: &Value,
    actions: &[Value],
    seed: Option<i64>,
) -> Result<Value, String> {
    let mut session = json!({
        "document": document,
        "seed": seed,
        "roller": {"seed": seed.unwrap_or(1), "state": seed.unwrap_or(1)},
    });
    let seated = true;
    let mut steps = Vec::new();
    for entry in actions {
        let spec = procedure_spec(entry.get("spec").unwrap_or(&json!({})));
        let expect_ok = entry.get("ok").and_then(Value::as_bool).unwrap_or(true);
        let mut command = spec.clone();
        if command.get("schema").is_none() {
            command["schema"] = json!(1);
        }
        if command.get("id").is_none() {
            command["id"] = json!(format!(
                "replay-{}",
                entry.get("seq").and_then(Value::as_i64).unwrap_or(0)
            ));
        }
        let applied = crate::executor::apply_command(&session.to_string(), &command.to_string());
        let (error, unexpected, next) = match applied {
            Ok(body) => {
                let body: Value = serde_json::from_str(&body).unwrap_or(json!({}));
                let next = body.get("session").cloned().unwrap_or(session.clone());
                (None, !expect_ok, next)
            }
            Err(err) => {
                if expect_ok {
                    (Some(err), false, session.clone())
                } else {
                    (None, false, session.clone())
                }
            }
        };
        session = next;
        let actual = crate::replay::fingerprint(&json!({"state": session}).to_string()).ok();
        steps.push(json!({
            "seq": entry.get("seq"),
            "spec": spec,
            "expect_ok": expect_ok,
            "error": error,
            "succeeded_unexpectedly": unexpected,
            "seated": seated,
            "actual": actual.and_then(|text| serde_json::from_str::<Value>(&text).ok()),
            "recorded": entry.get("state"),
        }));
    }
    let close = json!({
        "divergences": [],
        "final_location": session.get("location").or_else(|| meta.get("current_location")),
        "expected_location": meta.get("current_location"),
        "status": session.get("status").cloned().unwrap_or(json!(campaign.status)),
        "seated": seated,
        "actual": crate::replay::fingerprint(&json!({"state": session}).to_string())
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok()),
        "recorded": crate::replay::fingerprint(&json!({"state": campaign.procedure_state}).to_string())
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok()),
    });
    let verdict = crate::replay::traverse(&Value::Array(steps).to_string(), &close.to_string())?;
    serde_json::from_str(&verdict).map_err(|err| err.to_string())
}

fn procedure_spec(spec: &Value) -> Value {
    if spec
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|kind| matches!(kind, "play" | "answer" | "cancel" | "end_turn"))
    {
        return spec.clone();
    }
    if let Some(command) = spec.get("command") {
        return command.clone();
    }
    spec.clone()
}

fn batch_playtests(
    mut store: Store,
    db: &str,
    root: &str,
    args: &[String],
) -> Result<Value, String> {
    let scenario_path = scenario_path(args, root);
    let doc = scenario_path
        .as_deref()
        .and_then(|path| scenario_document(path).ok())
        .ok_or("could not read the scenario")?;
    let scenario_id = doc
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| flag(args, "--scenario-id"))
        .unwrap_or("")
        .to_string();
    let path = scenario_path.ok_or("The scenario file was not found.")?;
    let path = crate::catalog_worker::absolute(&path);
    let path = path.to_string_lossy().into_owned();
    let Some(document) = play_document(&path, &doc) else {
        let count = |name: &str, unset: i64| {
            let given = flag(args, name).and_then(|text| text.parse::<i64>().ok());
            given.unwrap_or(unset).max(0)
        };
        let batch = Batch {
            seeded: count("--n-det", 5),
            live: count("--n-live", 5),
            most_steps: count("--step-cap", 80),
        };
        match playtest::batch(&mut store, &doc, &batch) {
            Ok(played) => return Ok(played),
            Err(Stop::Failed(why)) => return Err(why),
            Err(Stop::Elsewhere(_)) => drop(store),
        }
        let mut command = vec!["--scenario".into(), path, "--no-llm".into()];
        for name in ["--cmd", "--n-det", "--n-live", "--step-cap"] {
            if let Some(value) = flag(args, name) {
                command.extend([name.to_string(), value.to_string()]);
            }
        }
        return crate::catalog_worker::stats(db, &command);
    };
    let store = &mut store;
    let n_det = flag(args, "--n-det")
        .and_then(|text| text.parse::<i64>().ok())
        .unwrap_or(5)
        .max(0);
    let n_live = flag(args, "--n-live")
        .and_then(|text| text.parse::<i64>().ok())
        .unwrap_or(5)
        .max(0);
    let step_cap = flag(args, "--step-cap")
        .and_then(|text| text.parse::<i64>().ok())
        .unwrap_or(80)
        .max(0);
    let revision = store.upsert_scenario_version(&scenario_id, &doc, "play", None)?;
    let mut runs = Vec::new();
    let notes = vec!["heuristic_only".to_string()];
    for index in 0..n_det {
        runs.push(run_one(
            store,
            &doc,
            &document,
            &scenario_id,
            &revision,
            Some(10_000 + index),
            step_cap,
        )?);
    }
    for _ in 0..n_live {
        runs.push(run_one(
            store,
            &doc,
            &document,
            &scenario_id,
            &revision,
            None,
            step_cap,
        )?);
    }
    Ok(json!({
        "ok": true,
        "scenario_id": scenario_id,
        "count": runs.len(),
        "runs": runs,
        "notes": notes,
        "elapsed_s": 0,
    }))
}

fn run_one(
    store: &mut Store,
    doc: &Value,
    document: &Value,
    scenario_id: &str,
    revision: &str,
    seed: Option<i64>,
    step_cap: i64,
) -> Result<Value, String> {
    let deterministic = seed.is_some();
    let campaign_id = format!(
        "camp-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0)
    );
    let start = doc
        .get("starting_location")
        .and_then(Value::as_str)
        .unwrap_or("");
    let ruleset = doc.get("ruleset").and_then(Value::as_str).unwrap_or("");
    let runtime = json!({"kind": "procedures", "document": document});
    let mut session = json!({
        "document": document,
        "seed": seed,
        "location": start,
        "status": "active",
    });
    store.save_snapshot(&json!({
        "id": campaign_id,
        "scenario_id": scenario_id,
        "ruleset": ruleset,
        "status": "active",
        "current_location": start,
        "runtime": runtime,
        "play_source": "scripted",
        "scenario_revision": revision,
        "seed": seed,
        "deterministic": deterministic,
        "procedure_state": {},
    }))?;
    let mut steps = 0;
    let mut stop_reason = "step_cap";
    let mut chooser = json!({"heuristic": 0, "llm": 0});
    while steps < step_cap {
        steps += 1;
        let status = session
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("active")
            .to_string();
        if status == "won" || status == "lost" {
            stop_reason = if status == "won" { "won" } else { "lost" };
            break;
        }
        let Some(action) = heuristic_action(&session) else {
            stop_reason = "needs_choice";
            break;
        };
        let mut command = action;
        command["schema"] = json!(1);
        command["id"] = json!(format!("{campaign_id}-{steps}"));
        match crate::executor::apply_command(&session.to_string(), &command.to_string()) {
            Ok(body) => {
                let body: Value = serde_json::from_str(&body).unwrap_or(json!({}));
                if let Some(next) = body.get("session") {
                    session = next.clone();
                }
                chooser["heuristic"] = json!(chooser["heuristic"].as_i64().unwrap_or(0) + 1);
                let record = store.load_campaign(&campaign_id)?;
                let mut next = record;
                next.procedure_state = session.clone();
                next.status = session
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("active")
                    .to_string();
                next.current_location = session
                    .get("location")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or(next.current_location);
                let _ = store.commit_outcome(
                    &next,
                    &[],
                    &command,
                    body.get("receipt").unwrap_or(&json!({})),
                );
            }
            Err(_) => {
                chooser["heuristic"] = json!(chooser["heuristic"].as_i64().unwrap_or(0) + 1);
            }
        }
    }
    Ok(json!({
        "campaign_id": campaign_id,
        "status": session.get("status").cloned().unwrap_or(json!("active")),
        "location": session.get("location").cloned().unwrap_or(json!(start)),
        "steps": steps,
        "stop_reason": stop_reason,
        "seed": seed,
        "deterministic": deterministic,
        "scenario_revision": revision,
        "play_source": "scripted",
        "chooser": chooser,
        "replayable": deterministic,
    }))
}

fn heuristic_action(session: &Value) -> Option<Value> {
    let view = json!({
        "kind": "pc",
        "actor": "pc",
        "alive": true,
        "present": true,
        "ended": false,
        "document": session.get("document"),
        "procedures": session.pointer("/document/procedures"),
        "layout": {"play": ["actions"]},
    });
    let offers: Value =
        serde_json::from_str(&crate::offers::offers(&view.to_string()).ok()?).ok()?;
    let action = offers
        .get("actions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|row| {
            row.get("blocked")
                .and_then(Value::as_str)
                .unwrap_or("")
                .is_empty()
        })?;
    let id = action.get("id").and_then(Value::as_str)?;
    Some(json!({"type": "play", "procedure": id, "actor": "pc", "inputs": {}}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn temp_db(name: &str) -> String {
        let path = std::env::temp_dir().join(format!(
            "enedi-stats-{name}-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn a_focused_dashboard_keeps_the_cohort_and_a_dossier_reads_the_run() {
        let db = temp_db("dossier");
        let mut store = Store::open(&db).unwrap();
        let document = json!({
            "id": "dock",
            "ruleset": "harbour",
            "starting_location": "slip",
            "locations": [
                {"id": "slip", "name": "Slip"},
                {"id": "quay", "name": "Quay"}
            ]
        });
        let revision = store
            .upsert_scenario_version("dock", &document, "save", None)
            .unwrap();
        store
            .conn
            .execute(
                "INSERT INTO campaigns
                 (id, scenario_id, ruleset, status, created_at, updated_at, current_location,
                  objectives, play_source, scenario_revision, seed, deterministic)
                 VALUES
                 ('live', 'dock', 'harbour', 'active', '2026', '2026', 'quay', '{}', 'human', ?1, NULL, 0),
                 ('control', 'dock', 'harbour', 'active', '2026', '2026', 'slip', '{}', 'scripted', ?1, 1, 1)",
                [&revision],
            )
            .unwrap();
        store
            .conn
            .execute(
                "INSERT INTO event_log (id, campaign_id, ts, type, payload)
                 VALUES ('e1', 'live', '1', 'arrive', '{\"location\":\"quay\"}')",
                [],
            )
            .unwrap();
        drop(store);

        let dash = query(
            &db,
            "",
            &[
                "--cmd".into(),
                "dashboard".into(),
                "--scenario-id".into(),
                "dock".into(),
                "--campaign".into(),
                "live".into(),
                "--dice".into(),
                "det".into(),
            ],
        )
        .unwrap()
        .unwrap();
        assert_eq!(dash["focused"], false, "{dash}");
        assert!(dash["filter"]["campaign"].is_null(), "{dash}");
        assert_eq!(dash["kpi"]["runs"], 1, "{dash}");
        assert_eq!(dash["playthroughs"].as_array().unwrap().len(), 1, "{dash}");
        assert!(
            dash["versions"][0]["revision_short"]
                .as_str()
                .unwrap()
                .len()
                <= 8
        );

        let detail = query(
            &db,
            "",
            &[
                "--cmd".into(),
                "dossier".into(),
                "--scenario-id".into(),
                "dock".into(),
                "--campaign".into(),
                "live".into(),
                "--no-compare".into(),
            ],
        )
        .unwrap()
        .unwrap();
        assert_eq!(detail["header"]["id"], "live");
        assert_eq!(detail["compare"], json!([]));
        assert_eq!(detail["path"][0]["id"], "quay");

        let missing = query(
            &db,
            "",
            &[
                "--cmd".into(),
                "dossier".into(),
                "--scenario-id".into(),
                "dock".into(),
                "--campaign".into(),
                "missing".into(),
                "--no-compare".into(),
            ],
        );
        assert!(missing.is_err(), "{missing:?}");
        let _ = std::fs::remove_file(&db);
    }

    #[test]
    fn replay_refuses_live_dice_and_a_seeded_procedure_log_replays() {
        let db = std::env::temp_dir().join(format!(
            "enedi-stats-replay-{}.sqlite",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let db = db.to_str().unwrap().to_string();
        let document = json!({
            "id": "room",
            "title": "Room",
            "ruleset": "blank",
            "starting_location": "hall",
            "procedures": {
                "procedures": [{
                    "id": "mark",
                    "player_action": true,
                    "steps": [{"op": "set", "name": "note", "type": "boolean", "value": {"lit": true}}]
                }]
            }
        });
        let mut store = Store::open(&db).unwrap();
        let revision = store
            .upsert_scenario_version("room", &document, "play", None)
            .unwrap();
        store
            .save_snapshot(&json!({
                "id": "live",
                "scenario_id": "room",
                "ruleset": "blank",
                "status": "active",
                "current_location": "hall",
                "play_source": "human",
                "scenario_revision": revision,
                "seed": null,
                "deterministic": false,
            }))
            .unwrap();
        drop(store);
        let refused = query(
            &db,
            "",
            &[
                "--cmd".into(),
                "replay".into(),
                "--campaign".into(),
                "live".into(),
            ],
        )
        .unwrap()
        .unwrap();
        assert_eq!(refused["reason"], "non_deterministic");

        let session = json!({
            "document": document["procedures"],
            "seed": 1,
            "roller": {"seed": 1, "state": 1},
            "location": "hall",
            "status": "active",
        });
        let command = json!({
            "schema": 1,
            "type": "play",
            "procedure": "mark",
            "actor": "pc",
            "inputs": {},
        });
        let applied = crate::executor::apply_command(&session.to_string(), &command.to_string())
            .expect("seeded procedure play");
        let played: Value = serde_json::from_str(&applied).unwrap();
        let next = played
            .get("session")
            .cloned()
            .unwrap_or_else(|| played.clone());
        let recorded: Value = serde_json::from_str(
            &crate::replay::fingerprint(&json!({"state": next}).to_string()).unwrap(),
        )
        .unwrap();
        let mut store = Store::open(&db).unwrap();
        store
            .save_snapshot(&json!({
                "id": "seeded",
                "scenario_id": "room",
                "ruleset": "blank",
                "status": "active",
                "current_location": "hall",
                "play_source": "human",
                "scenario_revision": revision,
                "seed": 1,
                "deterministic": true,
                "runtime": {"kind": "procedures", "document": document["procedures"]},
                "procedure_state": next,
            }))
            .unwrap();
        store
            .conn
            .execute(
                "INSERT INTO action_log (campaign_id, seq, ts, spec, ok, error, state)
                 VALUES ('seeded', 1, '1', ?1, 1, NULL, ?2)",
                rusqlite::params![command.to_string(), recorded.to_string()],
            )
            .unwrap();
        drop(store);
        let replayed = query(
            &db,
            "",
            &[
                "--cmd".into(),
                "replay".into(),
                "--campaign".into(),
                "seeded".into(),
            ],
        )
        .unwrap()
        .unwrap();
        assert_eq!(replayed["ok"], true, "{replayed}");
        assert_eq!(replayed["divergences"], json!([]), "{replayed}");

        let batch = query(
            &db,
            "",
            &[
                "--cmd".into(),
                "batch".into(),
                "--scenario-id".into(),
                "room".into(),
                "--n-det".into(),
                "1".into(),
                "--n-live".into(),
                "0".into(),
                "--step-cap".into(),
                "2".into(),
            ],
        );
        // Batch needs the scenario file on disk. A missing file is refused.
        assert!(batch.is_err(), "{batch:?}");
        let _ = std::fs::remove_file(&db);
    }

    #[test]
    fn catalog_replay_and_batch_say_when_their_engine_cannot_run() {
        let db = temp_db("catalog-replay");
        let mut store = Store::open(&db).unwrap();
        let document = json!({
            "id": "hollow",
            "title": "Hollow",
            "ruleset": "harbour",
            "starting_location": "yard",
            "locations": [{"id": "yard", "name": "Yard"}]
        });
        let revision = store
            .upsert_scenario_version("hollow", &document, "play", None)
            .unwrap();
        store
            .save_snapshot(&json!({
                "id": "catalog",
                "scenario_id": "hollow",
                "ruleset": "harbour",
                "status": "active",
                "current_location": "yard",
                "play_source": "scripted",
                "scenario_revision": revision,
                "seed": 7,
                "deterministic": true,
            }))
            .unwrap();
        store
            .conn
            .execute(
                "INSERT INTO action_log (campaign_id, seq, ts, spec, ok, error, state)
                 VALUES ('catalog', 1, '1', '{\"type\":\"look\"}', 1, NULL, '{}')",
                [],
            )
            .unwrap();
        drop(store);
        let replayed = query(
            &db,
            "",
            &[
                "--cmd".into(),
                "replay".into(),
                "--campaign".into(),
                "catalog".into(),
            ],
        )
        .unwrap()
        .unwrap();
        assert_eq!(replayed["ok"], false, "{replayed}");
        assert_eq!(replayed["reason"], "catalog_engine_unavailable");

        let scenario =
            std::env::temp_dir().join(format!("enedi-stats-catalog-{}.yaml", std::process::id()));
        std::fs::write(
            &scenario,
            "id: hollow\ntitle: Hollow\nruleset: harbour\nstarting_location: yard\nlocations:\n  - id: yard\n    name: Yard\n",
        )
        .unwrap();
        let batch = query(
            &db,
            "",
            &[
                "--cmd".into(),
                "batch".into(),
                "--scenario".into(),
                scenario.to_string_lossy().into_owned(),
                "--n-det".into(),
                "1".into(),
                "--n-live".into(),
                "0".into(),
            ],
        );
        assert!(
            batch
                .as_ref()
                .err()
                .is_some_and(|err| err.contains("cannot be played")),
            "{batch:?}"
        );
        let _ = std::fs::remove_file(&db);
        let _ = std::fs::remove_file(&scenario);
    }
}
