//! Playtest inspection reads on the live campaign connection.
//!
//! Python used to issue these SELECT statements through the host handle.
//! The queries stay here so the host adapter does not own the SQL.

use crate::store::Store;
use rusqlite::{params_from_iter, types::Value as SqlValue, Connection};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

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

    pub fn end_read(&mut self) -> Result<(), String> {
        if !self.conn.is_autocommit() {
            self.conn
                .execute_batch("ROLLBACK")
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

/// Which Stats panels apply to a scenario and the events it has already written.
pub fn feature_manifest(
    scenario_doc: Option<&Value>,
    ruleset_id: Option<&str>,
    profile: Option<&Value>,
    observed_event_types: &HashSet<String>,
) -> Value {
    let doc = scenario_doc.cloned().unwrap_or_else(|| json!({}));
    let ruleset = ruleset_id
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .or_else(|| doc.get("ruleset").and_then(Value::as_str))
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let profile = profile.cloned().unwrap_or_else(|| json!({}));
    let sheet = text(profile.get("sheet")).trim().to_lowercase();
    let family = {
        let named = text(profile.get("family"));
        if named.trim().is_empty() {
            ruleset.clone()
        } else {
            named.trim().to_lowercase()
        }
    };
    let labels = profile.get("labels").cloned().unwrap_or_else(|| json!({}));
    let mut panels: HashSet<&str> = ["kpi", "outcomes_by_source", "stuck", "versions", "checks"]
        .into_iter()
        .collect();
    let places = doc.get("locations").and_then(Value::as_array);
    if places.is_some_and(|rows| !rows.is_empty()) {
        panels.insert("routes");
    }
    let mut has_discoveries = false;
    let mut has_climate = false;
    let mut has_clocks = false;
    let mut has_encounters = doc.get("encounters").is_some_and(|row| truthy(Some(row)));
    let has_objectives = doc.get("objectives").is_some_and(|row| truthy(Some(row)));
    let mut has_aspects = false;
    let mut has_sanity = truthy(profile.get("sanity"));
    let has_journal = truthy(doc.get("journal")) || truthy(doc.get("journal_file"));
    for loc in places.into_iter().flatten() {
        if !loc.is_object() {
            continue;
        }
        if truthy(loc.get("features")) || truthy(loc.get("items")) {
            has_discoveries = true;
        }
        if truthy(loc.get("environment")) {
            has_climate = true;
        }
        if truthy(loc.get("clock")) || truthy(loc.get("clocks")) {
            has_clocks = true;
        }
        for feat in loc
            .get("features")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if feat.is_object() && (truthy(feat.get("clock")) || truthy(feat.get("clocks"))) {
                has_clocks = true;
            }
        }
    }
    for item in doc
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if item.is_object() {
            has_discoveries = true;
            if truthy(item.get("light")) {
                has_climate = true;
            }
        }
    }
    for enemy in doc
        .get("enemies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if enemy.is_object()
            && (enemy.get("hp").is_some_and(|row| !row.is_null())
                || truthy(enemy.get("attack_table"))
                || truthy(enemy.get("to_hit")))
        {
            has_encounters = true;
        }
        if enemy.is_object() && truthy(enemy.get("clocks")) {
            has_clocks = true;
        }
    }
    for member in doc
        .get("party")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if !member.is_object() {
            continue;
        }
        if truthy(member.get("dice")) {
            panels.insert("pool_faces");
        }
        if truthy(member.get("aspects"))
            || truthy(member.get("stunts"))
            || member
                .get(crate::catalogues::stats_party_points_key())
                .is_some_and(|row| !row.is_null())
        {
            has_aspects = true;
        }
        if member.get("attention").is_some_and(|row| !row.is_null())
            || member
                .get("refresh_attention")
                .is_some_and(|row| !row.is_null())
        {
            panels.insert(crate::catalogues::stats_protocol_panel());
        }
        if member.get("sanity").is_some_and(|row| !row.is_null())
            || member.get("max_sanity").is_some_and(|row| !row.is_null())
        {
            has_sanity = true;
        }
    }
    if has_discoveries || has_journal || truthy(doc.get("facts")) {
        panels.insert("discoveries");
    }
    if has_objectives {
        panels.insert("objectives");
    }
    if has_encounters {
        panels.insert("combat");
    }
    if has_climate {
        panels.insert("climate");
    }
    if has_clocks {
        panels.insert("clocks");
    }
    if has_sanity {
        panels.insert("sanity");
    }
    if truthy(profile.get("pool")) || crate::catalogues::stats_sheet_is_pool(&sheet) {
        panels.insert("pool_faces");
    }
    if truthy(profile.get("hands")) {
        panels.insert("hands_resource");
    }
    if crate::catalogues::stats_sheet_is_aspects(&sheet) || has_aspects {
        panels.insert("aspects");
    }
    if truthy(profile.get(crate::catalogues::stats_protocol_panel()))
        || crate::catalogues::stats_sheet_is_protocol(&sheet)
    {
        panels.insert(crate::catalogues::stats_protocol_panel());
    }
    if truthy(profile.get("reactions")) {
        panels.insert("reactions");
    }
    if observed_event_types.iter().any(|kind| {
        matches!(
            kind.as_str(),
            "attack_pending" | "strike" | "enemy_attack" | "damage" | "victory" | "rout"
        )
    }) {
        panels.insert("combat");
    }
    if observed_event_types
        .iter()
        .any(|kind| matches!(kind.as_str(), "climate" | "lit_heal" | "remain"))
    {
        panels.insert("climate");
    }
    if observed_event_types
        .iter()
        .any(|kind| matches!(kind.as_str(), "sanity" | "omen" | "cure"))
    {
        panels.insert("sanity");
    }
    if observed_event_types.contains(crate::catalogues::stats_protocol_event()) {
        panels.insert(crate::catalogues::stats_protocol_panel());
    }
    if observed_event_types.contains("reaction") {
        panels.insert("reactions");
    }
    let clusters: [(&str, &[&str]); 7] = [
        ("moves", &["move", "arrive", "force_exit", "depart"]),
        (
            "discoveries",
            &[
                "glance",
                "look",
                "examine",
                "study",
                "recall",
                "read",
                "take",
                "fact",
                "fact_learned",
                "journal",
            ],
        ),
        ("checks", &["ability_used", "roll_round"]),
        (
            "combat",
            &[
                "attack_pending",
                "reaction",
                "enemy_attack",
                "strike",
                "damage",
                "heal",
                "rout",
                "victory",
                "status",
            ],
        ),
        ("climate", &["climate", "remain", "lit_heal", "break_item"]),
        ("mind", &["sanity", "omen", "cure", "death"]),
        ("protocol", &[crate::catalogues::stats_protocol_event()]),
    ];
    let mut event_clusters = Map::new();
    let blocked = ["blocked"];
    let all_clusters = clusters
        .iter()
        .copied()
        .chain(std::iter::once(("blocked", blocked.as_slice())));
    for (name, types) in all_clusters {
        let present = observed_event_types.is_empty()
            || types
                .iter()
                .any(|kind| observed_event_types.contains(*kind))
            || matches!(name, "moves" | "checks" | "blocked");
        if present {
            event_clusters.insert(name.into(), json!(types));
        }
    }
    let mut panel_list: Vec<&str> = panels.into_iter().collect();
    panel_list.sort_unstable();
    json!({
        "panels": panel_list,
        "labels": labels,
        "sheet": sheet,
        "family": family,
        "ruleset": ruleset,
        "event_clusters": event_clusters,
        "roll_format": if sheet.is_empty() { "generic" } else { sheet.as_str() },
    })
}

impl Store {
    /// Aggregate Stats for one scenario cohort.
    #[allow(clippy::too_many_arguments)]
    pub fn stats_dashboard(
        &self,
        scenario_id: &str,
        scenario_doc: Option<&Value>,
        profile: Option<&Value>,
        source: Option<&str>,
        revision: Option<&str>,
        deterministic: Option<bool>,
        campaign_id: Option<&str>,
        live_revision: Option<&str>,
        omit_playthroughs: bool,
    ) -> Result<Value, String> {
        let cohort = RunFilter {
            scenario_id: scenario_id.to_string(),
            source: source.filter(|value| *value != "all").map(str::to_string),
            revision: revision
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            deterministic,
            campaign_id: None,
        };
        let mut scope = cohort.clone();
        if let Some(id) = campaign_id.filter(|value| !value.is_empty()) {
            scope.campaign_id = Some(id.to_string());
        }
        let mut pins = Map::new();
        let (rows, cohort_rows) = if omit_playthroughs {
            let mut rows = self.stats_run_summaries(&scope, false, true)?;
            if scope.campaign_id.is_some() && rows.is_empty() {
                scope = cohort.clone();
                rows = self.stats_run_summaries(&scope, false, true)?;
            }
            if scenario_doc.is_none() && !rows.is_empty() {
                pins = self
                    .stats_pinned_documents(&scope, true)?
                    .as_object()
                    .cloned()
                    .unwrap_or_default();
            }
            (rows.clone(), rows)
        } else {
            let cohort_rows = self.stats_run_summaries(&cohort, true, true)?;
            let mut rows = if let Some(id) = campaign_id.filter(|value| !value.is_empty()) {
                cohort_rows
                    .iter()
                    .filter(|row| text(row.get("id")) == id)
                    .cloned()
                    .collect::<Vec<_>>()
            } else {
                cohort_rows.clone()
            };
            if campaign_id.filter(|value| !value.is_empty()).is_some() && rows.is_empty() {
                scope = cohort.clone();
                rows = cohort_rows.clone();
            }
            if !cohort_rows.is_empty() {
                pins = self
                    .stats_pinned_documents(&cohort, false)?
                    .as_object()
                    .cloned()
                    .unwrap_or_default();
            }
            (rows, cohort_rows)
        };
        let doc = if let Some(document) = scenario_doc {
            document.clone()
        } else {
            rows.iter()
                .find_map(|row| pins.get(&text(row.get("scenario_revision"))).cloned())
                .unwrap_or_else(|| json!({}))
        };
        let observed: HashSet<String> = if rows.is_empty() {
            HashSet::new()
        } else {
            self.stats_event_types(&scope)?.into_iter().collect()
        };
        let ruleset = {
            let named = text(doc.get("ruleset"));
            if !named.is_empty() {
                named
            } else {
                rows.first()
                    .map(|row| text(row.get("ruleset")))
                    .unwrap_or_default()
            }
        };
        let mut manifest = feature_manifest(Some(&doc), Some(&ruleset), profile, &observed);
        let panels: HashSet<String> = manifest
            .get("panels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|row| row.as_str().map(str::to_string))
            .collect();
        let n = rows.len() as i64;
        let mut outcomes: BTreeMap<String, i64> = BTreeMap::new();
        let mut by_source: BTreeMap<String, i64> = BTreeMap::new();
        let mut event_counts: Vec<i64> = Vec::new();
        let mut deterministic_count = 0i64;
        for row in &rows {
            let outcome = outcome(
                row.get("status").and_then(Value::as_str),
                truthy(row.get("victory")),
                truthy(row.get("death")),
            );
            *outcomes.entry(outcome).or_insert(0) += 1;
            let source_name = {
                let named = text(row.get("play_source"));
                if named.is_empty() {
                    "unknown".into()
                } else {
                    named
                }
            };
            *by_source.entry(source_name).or_insert(0) += 1;
            event_counts.push(row.get("event_count").and_then(Value::as_i64).unwrap_or(0));
            if truthy(row.get("deterministic")) {
                deterministic_count += 1;
            }
        }
        event_counts.sort_unstable();
        let kpi = json!({
            "runs": n,
            "win_rate": pct(*outcomes.get("won").unwrap_or(&0), n),
            "loss_rate": pct(*outcomes.get("lost").unwrap_or(&0), n),
            "incomplete_rate": pct(
                outcomes.get("incomplete").unwrap_or(&0) + outcomes.get("active").unwrap_or(&0),
                n
            ),
            "median_events": percentile(&event_counts, 0.5),
            "p90_events": percentile(&event_counts, 0.9),
            "deterministic_pct": pct(deterministic_count, n),
        });
        let mut reached: HashMap<String, HashSet<String>> = HashMap::new();
        let mut discovery_reached: HashMap<String, HashSet<String>> = HashMap::new();
        let mut examined: HashMap<String, HashSet<String>> = HashMap::new();
        let mut completed: HashMap<String, HashSet<String>> = HashMap::new();
        let mut stuck_attempts: HashMap<(String, String), i64> = HashMap::new();
        let mut stuck_order: Vec<(String, String)> = Vec::new();
        let mut stuck_runs: HashMap<(String, String), HashSet<String>> = HashMap::new();
        for row in &rows {
            let id = text(row.get("id"));
            let place = text(row.get("current_location"));
            if panels.contains("routes") {
                reached.entry(place.clone()).or_default().insert(id.clone());
            }
            if panels.contains("discoveries") {
                discovery_reached.entry(place).or_default().insert(id);
            }
        }
        let mut types = HashSet::from(["blocked".to_string()]);
        if panels.contains("routes") || panels.contains("discoveries") {
            types.insert("move".into());
            types.insert("arrive".into());
        }
        if panels.contains("discoveries") {
            types.insert("examine".into());
        }
        if panels.contains("objectives") {
            types.insert("objective".into());
        }
        types.retain(|kind| observed.contains(kind));
        if !types.is_empty() {
            let mut type_list: Vec<String> = types.into_iter().collect();
            type_list.sort();
            for event in self.stats_panel_events(
                &scope,
                &type_list,
                type_list.iter().any(|kind| kind == "blocked"),
            )? {
                let cid = text(event.get("campaign_id"));
                let kind = text(event.get("type"));
                let payload = parse_payload(event.get("payload"));
                if kind == "move" || kind == "arrive" {
                    if let Some(to) = payload.get("to").and_then(Value::as_str) {
                        reached
                            .entry(to.to_string())
                            .or_default()
                            .insert(cid.clone());
                        discovery_reached
                            .entry(to.to_string())
                            .or_default()
                            .insert(cid.clone());
                    }
                    if let Some(location) = payload.get("location").and_then(Value::as_str) {
                        reached
                            .entry(location.to_string())
                            .or_default()
                            .insert(cid.clone());
                    }
                } else if kind == "blocked" {
                    let key = (
                        payload
                            .get("kind")
                            .and_then(Value::as_str)
                            .unwrap_or("blocked")
                            .to_string(),
                        payload
                            .get("reason")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .chars()
                            .take(80)
                            .collect::<String>(),
                    );
                    if !stuck_attempts.contains_key(&key) {
                        stuck_order.push(key.clone());
                    }
                    *stuck_attempts.entry(key.clone()).or_insert(0) += 1;
                    stuck_runs.entry(key).or_default().insert(cid);
                } else if kind == "examine" {
                    if let Some(feature) = payload.get("feature").and_then(Value::as_str) {
                        examined.entry(feature.to_string()).or_default().insert(cid);
                    }
                } else if kind == "objective"
                    && payload.get("name").and_then(Value::as_str).is_some()
                    && matches!(
                        payload.get("status").and_then(Value::as_str),
                        Some("complete" | "won" | "done")
                    )
                {
                    completed
                        .entry(text(payload.get("name")))
                        .or_default()
                        .insert(cid);
                }
            }
        }
        stuck_order.sort_by(|left, right| {
            stuck_attempts
                .get(right)
                .unwrap_or(&0)
                .cmp(stuck_attempts.get(left).unwrap_or(&0))
        });
        let stuck: Vec<Value> = stuck_order
            .into_iter()
            .take(12)
            .map(|(kind, reason)| {
                let count = *stuck_attempts
                    .get(&(kind.clone(), reason.clone()))
                    .unwrap_or(&0);
                let runs = stuck_runs
                    .get(&(kind.clone(), reason.clone()))
                    .map(|rows| rows.len() as i64)
                    .unwrap_or(0);
                json!({
                    "kind": kind,
                    "reason": reason,
                    "count": count,
                    "rate": pct(runs, n),
                })
            })
            .collect();
        let mut discoveries = Vec::new();
        if panels.contains("discoveries") {
            let start = text(doc.get("starting_location"));
            for loc in doc
                .get("locations")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if !loc.is_object() {
                    continue;
                }
                let place = text(loc.get("id"));
                let reached_place = discovery_reached.get(&place).cloned().unwrap_or_default();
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
                    if !feat.is_object() || text(feat.get("id")).is_empty() {
                        continue;
                    }
                    let fid = text(feat.get("id"));
                    let found_set = examined.get(&fid).cloned().unwrap_or_default();
                    let found = if place == start {
                        found_set.len() as i64
                    } else {
                        found_set.intersection(&reached_place).count() as i64
                    };
                    let named = text(feat.get("name"));
                    let name = if named.is_empty() { fid.clone() } else { named };
                    discoveries.push(json!({
                        "id": fid,
                        "name": name,
                        "place": place,
                        "found": found,
                        "denom": denom,
                        "rate": pct(found, denom),
                    }));
                }
            }
        }
        let mut chooser = Map::new();
        if !rows.is_empty() {
            for row in self.stats_choosers(&scope)? {
                chooser.insert(
                    text(row.get("chooser")),
                    json!(row.get("count").and_then(Value::as_i64).unwrap_or(0)),
                );
            }
        }
        if !chooser.is_empty() {
            let mut next: Vec<String> = panels.iter().cloned().collect();
            if !next.iter().any(|name| name == "chooser") {
                next.push("chooser".into());
            }
            next.sort();
            if let Some(map) = manifest.as_object_mut() {
                map.insert("panels".into(), json!(next));
            }
        }
        let mut objectives = Vec::new();
        if panels.contains("objectives") {
            for row in &rows {
                let parsed = parse_payload(row.get("objectives"));
                if let Some(map) = parsed.as_object() {
                    for (name, state) in map {
                        if matches!(
                            state.get("status").and_then(Value::as_str),
                            Some("complete" | "won" | "done")
                        ) {
                            completed
                                .entry(name.clone())
                                .or_default()
                                .insert(text(row.get("id")));
                        }
                    }
                }
            }
            for obj in doc
                .get("objectives")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if !obj.is_object() {
                    continue;
                }
                let name = {
                    let named = text(obj.get("name"));
                    if named.is_empty() {
                        text(obj.get("id"))
                    } else {
                        named
                    }
                };
                if name.is_empty() {
                    continue;
                }
                let done = completed
                    .get(&name)
                    .map(|rows| rows.len() as i64)
                    .unwrap_or(0);
                objectives.push(json!({
                    "name": name,
                    "complete": done,
                    "total": n,
                    "rate": pct(done, n),
                }));
            }
        }
        let (check_pass, check_fail) = if rows.is_empty() {
            (0, 0)
        } else {
            self.stats_check_counts(&scope)?
        };
        let versions = version_rows(self, &cohort, live_revision)?;
        let mut payload = json!({
            "scenario_id": scenario_id,
            "manifest": manifest,
            "filter": {
                "source": source.unwrap_or("all"),
                "revision": revision,
                "deterministic": deterministic,
                "campaign": scope.campaign_id,
            },
            "kpi": kpi,
            "outcomes": outcomes,
            "outcomes_by_source": by_source,
            "routes": if panels.contains("routes") { json!(routes(&doc, n, &reached)) } else { json!([]) },
            "stuck": stuck,
            "versions": versions,
            "discoveries": discoveries,
            "objectives": objectives,
            "checks": {
                "pass": check_pass,
                "fail": check_fail,
                "pass_rate": pct(check_pass, check_pass + check_fail),
            },
            "chooser": chooser,
            "empty": cohort_rows.is_empty(),
            "focused": scope.campaign_id.is_some(),
        });
        if !omit_playthroughs {
            payload.as_object_mut().unwrap().insert(
                "playthroughs".into(),
                json!(grid_rows(scenario_id, &cohort_rows, &pins)),
            );
        }
        Ok(payload)
    }

    /// One playthrough's Stats dossier.
    pub fn stats_dossier(
        &self,
        campaign_id: &str,
        scenario_id: Option<&str>,
        profile: Option<&Value>,
    ) -> Result<Value, String> {
        let campaign = campaign_stats_row(self, campaign_id)?;
        if let Some(expected) = scenario_id.filter(|value| !value.is_empty()) {
            if text(campaign.get("scenario_id")) != expected {
                return Err(format!(
                    "Campaign {campaign_id:?} is not in scenario {expected:?}"
                ));
            }
        }
        let events = self.event_rows(campaign_id)?;
        let rolls = roll_rows(self, campaign_id)?;
        let actions = self.load_action_log(campaign_id)?;
        let revision = text(campaign.get("scenario_revision"));
        let pin = if revision.is_empty() {
            None
        } else {
            self.load_scenario_version(&revision)?
        };
        let doc = pin
            .as_ref()
            .and_then(|row| row.get("document"))
            .cloned()
            .unwrap_or_else(|| json!({}));
        let observed: HashSet<String> = events.iter().map(|row| text(row.get("type"))).collect();
        let manifest = feature_manifest(
            Some(&doc),
            Some(&text(campaign.get("ruleset"))),
            profile,
            &observed,
        );
        let place_names = location_names(&doc);
        let mut path = Vec::new();
        for event in &events {
            let kind = text(event.get("type"));
            if kind == "move" || kind == "arrive" {
                let payload = event.get("payload").cloned().unwrap_or_else(|| json!({}));
                let to = payload
                    .get("to")
                    .and_then(Value::as_str)
                    .or_else(|| payload.get("location").and_then(Value::as_str))
                    .unwrap_or("");
                if !to.is_empty() {
                    path.push(json!({
                        "id": to,
                        "name": place_names
                            .iter()
                            .find(|(id, _)| id == to)
                            .map(|(_, name)| name.clone())
                            .unwrap_or_else(|| to.to_string()),
                        "ts": event.get("ts").cloned().unwrap_or(Value::Null),
                    }));
                }
            }
        }
        let blocked: Vec<Value> = events
            .iter()
            .filter(|row| text(row.get("type")) == "blocked")
            .cloned()
            .collect();
        let mut timeline = Vec::new();
        for event in &events {
            timeline.push(json!({
                "kind": "event",
                "type": event.get("type").cloned().unwrap_or(Value::Null),
                "ts": event.get("ts").cloned().unwrap_or(Value::Null),
                "payload": event.get("payload").cloned().unwrap_or_else(|| json!({})),
            }));
        }
        for roll in &rolls {
            timeline.push(json!({
                "kind": "roll",
                "type": "roll",
                "ts": roll.get("ts").cloned().unwrap_or(Value::Null),
                "payload": {
                    "actor": roll.get("actor").cloned().unwrap_or(Value::Null),
                    "formula": roll.get("formula").cloned().unwrap_or(Value::Null),
                    "total": roll.get("total").cloned().unwrap_or(Value::Null),
                    "purpose": roll.get("purpose").cloned().unwrap_or(Value::Null),
                    "outcome": roll.get("outcome").cloned().unwrap_or(Value::Null),
                    "dice": roll.get("dice").cloned().unwrap_or(Value::Null),
                },
            }));
        }
        timeline.sort_by_key(|left| text(left.get("ts")));
        let mut chooser: BTreeMap<String, i64> = BTreeMap::new();
        for action in &actions {
            let name = text(action.get("chooser"));
            if !name.is_empty() {
                *chooser.entry(name).or_insert(0) += 1;
            }
        }
        let det = truthy(campaign.get("deterministic"));
        let replayable = det
            && campaign.get("seed").is_some_and(|row| !row.is_null())
            && pin.is_some()
            && !actions.is_empty();
        let last_location = campaign
            .get("current_location")
            .cloned()
            .unwrap_or(Value::Null);
        let last_location_name = match last_location.as_str() {
            Some(last) => json!(place_names
                .iter()
                .find(|(id, _)| id == last)
                .map(|(_, name)| name.clone())
                .unwrap_or_else(|| last.to_string())),
            None => last_location.clone(),
        };
        Ok(json!({
            "header": {
                "id": campaign.get("id").cloned().unwrap_or(Value::Null),
                "outcome": outcome(
                    campaign.get("status").and_then(Value::as_str),
                    observed.contains("victory"),
                    observed.contains("death"),
                ),
                "status": campaign.get("status").cloned().unwrap_or(Value::Null),
                "play_source": campaign.get("play_source").cloned().unwrap_or(Value::Null),
                "deterministic": det,
                "seed": campaign.get("seed").cloned().unwrap_or(Value::Null),
                "scenario_revision": campaign.get("scenario_revision").cloned().unwrap_or(Value::Null),
                "revision_short": revision.chars().take(8).collect::<String>(),
                "created_at": campaign.get("created_at").cloned().unwrap_or(Value::Null),
                "updated_at": campaign.get("updated_at").cloned().unwrap_or(Value::Null),
                "last_location": last_location,
                "last_location_name": last_location_name,
                "replayable": replayable,
            },
            "manifest": manifest,
            "path": path,
            "timeline": timeline,
            "blocked": blocked,
            "rolls": rolls,
            "actions": actions,
            "objectives": parse_payload(campaign.get("objectives")),
            "chooser": chooser,
            "compare": [],
            "edited_since": false,
        }))
    }
}

fn campaign_stats_row(store: &Store, campaign_id: &str) -> Result<Value, String> {
    store
        .connection()
        .query_row(
            "SELECT id, scenario_id, ruleset, status, play_source, scenario_revision,
                    seed, deterministic, created_at, updated_at, current_location, objectives
             FROM campaigns WHERE id = ?",
            [campaign_id],
            |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "scenario_id": row.get::<_, String>(1)?,
                    "ruleset": row.get::<_, String>(2)?,
                    "status": row.get::<_, String>(3)?,
                    "play_source": row.get::<_, Option<String>>(4)?,
                    "scenario_revision": row.get::<_, Option<String>>(5)?,
                    "seed": row.get::<_, Option<i64>>(6)?,
                    "deterministic": row.get::<_, i64>(7)? != 0,
                    "created_at": row.get::<_, String>(8)?,
                    "updated_at": row.get::<_, String>(9)?,
                    "current_location": row.get::<_, Option<String>>(10)?,
                    "objectives": row.get::<_, Option<String>>(11)?,
                }))
            },
        )
        .map_err(|err| format!("No campaign {campaign_id:?}: {err}"))
}

fn roll_rows(store: &Store, campaign_id: &str) -> Result<Vec<Value>, String> {
    let mut rows = query_maps(
        store.connection(),
        "SELECT id, ts, actor, formula, total, dice, modifier, purpose, outcome
         FROM roll_log WHERE campaign_id = ? ORDER BY rowid",
        &[SqlValue::Text(campaign_id.to_string())],
    )?;
    for row in &mut rows {
        let dice = match row.get("dice") {
            Some(Value::String(text)) => serde_json::from_str(text).unwrap_or_else(|_| json!([])),
            Some(other) => other.clone(),
            None => json!([]),
        };
        if let Some(map) = row.as_object_mut() {
            map.insert("dice".into(), dice);
        }
    }
    Ok(rows)
}

fn version_rows(
    store: &Store,
    filter: &RunFilter,
    live_revision: Option<&str>,
) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for row in store.stats_versions(filter)? {
        let wins = row.get("wins").and_then(Value::as_i64).unwrap_or(0);
        let n = row.get("play_count").and_then(Value::as_i64).unwrap_or(0);
        let revision = text(row.get("revision"));
        out.push(json!({
            "revision": revision,
            "scenario_id": row.get("scenario_id").cloned().unwrap_or(Value::Null),
            "captured_at": row.get("captured_at").cloned().unwrap_or(Value::Null),
            "source": row.get("source").cloned().unwrap_or(Value::Null),
            "play_count": n,
            "revision_short": revision.chars().take(8).collect::<String>(),
            "win_rate": pct(wins, n),
            "is_live": live_revision.is_some_and(|live| live == revision),
        }));
    }
    Ok(out)
}

fn grid_rows(scenario_id: &str, rows: &[Value], pins: &Map<String, Value>) -> Vec<Value> {
    let names: HashMap<String, Vec<(String, String)>> = pins
        .iter()
        .map(|(revision, doc)| (revision.clone(), location_names(doc)))
        .collect();
    rows.iter()
        .map(|row| {
            let revision = text(row.get("scenario_revision"));
            let last_location = row.get("current_location").cloned().unwrap_or(Value::Null);
            let location = text(row.get("current_location"));
            let last_location_name = match last_location.as_str() {
                Some(_) => json!(names
                    .get(&revision)
                    .and_then(|places| {
                        places
                            .iter()
                            .find(|(id, _)| id == &location)
                            .map(|(_, name)| name.clone())
                    })
                    .unwrap_or(location)),
                None => Value::Null,
            };
            let action_count = row.get("action_count").and_then(Value::as_i64).unwrap_or(0);
            let play_source = {
                let named = text(row.get("play_source"));
                if named.is_empty() {
                    "unknown".into()
                } else {
                    named
                }
            };
            json!({
                "id": row.get("id").cloned().unwrap_or(Value::Null),
                "scenario_id": scenario_id,
                "status": row.get("status").cloned().unwrap_or(Value::Null),
                "outcome": outcome(
                    row.get("status").and_then(Value::as_str),
                    truthy(row.get("victory")),
                    truthy(row.get("death")),
                ),
                "play_source": play_source,
                "scenario_revision": row.get("scenario_revision").cloned().unwrap_or(Value::Null),
                "revision_short": revision.chars().take(8).collect::<String>(),
                "seed": row.get("seed").cloned().unwrap_or(Value::Null),
                "deterministic": truthy(row.get("deterministic")),
                "replayable": truthy(row.get("deterministic"))
                    && row.get("seed").is_some_and(|value| !value.is_null())
                    && pins.contains_key(&revision)
                    && action_count > 0,
                "created_at": row.get("created_at").cloned().unwrap_or(Value::Null),
                "updated_at": row.get("updated_at").cloned().unwrap_or(Value::Null),
                "last_location": last_location,
                "last_location_name": last_location_name,
                "event_count": row.get("event_count").cloned().unwrap_or(json!(0)),
                "action_count": action_count,
                "roll_count": row.get("roll_count").cloned().unwrap_or(json!(0)),
            })
        })
        .collect()
}

fn routes(doc: &Value, n: i64, reached: &HashMap<String, HashSet<String>>) -> Vec<Value> {
    let start = text(doc.get("starting_location"));
    location_names(doc)
        .into_iter()
        .map(|(id, name)| {
            let count = if id == start {
                n
            } else {
                reached.get(&id).map(|rows| rows.len() as i64).unwrap_or(0)
            };
            json!({
                "id": id,
                "name": name,
                "reached": count,
                "total": n,
                "rate": pct(count, n),
            })
        })
        .collect()
}

fn location_names(doc: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut index = HashMap::new();
    for loc in doc
        .get("locations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if !truthy(loc.get("id")) {
            continue;
        }
        let id = text(loc.get("id"));
        let named = text(loc.get("name"));
        let name = if named.is_empty() { id.clone() } else { named };
        if let Some(slot) = index.get(&id).copied() {
            out[slot] = (id, name);
        } else {
            index.insert(id.clone(), out.len());
            out.push((id, name));
        }
    }
    out
}

fn outcome(status: Option<&str>, victory: bool, death: bool) -> String {
    match status {
        Some("won") => "won".into(),
        Some("lost") => "lost".into(),
        _ if victory => "won".into(),
        _ if death => "lost".into(),
        Some("") | None | Some("active") => "incomplete".into(),
        Some(other) => other.into(),
    }
}

fn pct(num: i64, n: i64) -> f64 {
    if n == 0 {
        0.0
    } else {
        python_round_1(100.0 * num as f64 / n as f64)
    }
}

/// Python 3 `round(value, 1)`: halfway cases go to the even digit.
fn python_round_1(value: f64) -> f64 {
    let scaled = value * 10.0;
    let floor = scaled.floor();
    let frac = scaled - floor;
    let rounded = if (frac - 0.5).abs() <= f64::EPSILON * scaled.abs().max(1.0) {
        if (floor as i64) % 2 == 0 {
            floor
        } else {
            floor + 1.0
        }
    } else if frac > 0.5 {
        floor + 1.0
    } else {
        floor
    };
    rounded / 10.0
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
    python_round_1(vals[f] as f64 + (vals[c] - vals[f]) as f64 * (k - f as f64))
}

fn parse_payload(value: Option<&Value>) -> Value {
    match value {
        Some(Value::String(text)) => serde_json::from_str(text).unwrap_or_else(|_| json!({})),
        Some(other) => other.clone(),
        None => json!({}),
    }
}

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(other) if !other.is_null() => other.to_string().trim_matches('"').to_string(),
        _ => String::new(),
    }
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => {
            number.as_i64().unwrap_or(0) != 0 || number.as_f64() == Some(1.0)
        }
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(rows)) => !rows.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn an_empty_cohort_reports_no_runs() {
        let store = Store::open(":memory:").unwrap();
        let doc = json!({
            "id": "square",
            "ruleset": "blank",
            "starting_location": "square",
            "locations": [{"id": "square", "name": "Square"}],
        });
        let dash = store
            .stats_dashboard(
                "square",
                Some(&doc),
                Some(&json!({"sheet": "written", "family": "blank"})),
                None,
                None,
                None,
                None,
                None,
                false,
            )
            .unwrap();
        assert_eq!(dash["empty"], json!(true));
        assert_eq!(dash["kpi"]["runs"], json!(0));
        assert!(dash["playthroughs"].as_array().unwrap().is_empty());
        assert!(dash["manifest"]["panels"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row == "routes"));
    }
}
