//! Playtest inspection reads on the live campaign connection.
//!
//! Python used to issue these SELECT statements through the host handle.
//! The queries stay here so the host adapter does not own the SQL.

use crate::store::Store;
use rusqlite::{params_from_iter, types::Value as SqlValue, Connection};
use serde_json::{json, Map, Value};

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
