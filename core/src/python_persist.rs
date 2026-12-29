//! PyO3 handles that keep the live campaign connection in Rust.

#![cfg(feature = "python")]

use crate::archive::Archive;
use crate::host_store::{HostAction, SeatedIdentity};
use crate::store::Store;
use pyo3::{exceptions::PyValueError, prelude::*};
use serde_json::Value;
use std::ops::{Deref, DerefMut};
use std::sync::{Mutex, MutexGuard};

use crate::stats::RunFilter;

fn decode<T: serde::de::DeserializeOwned>(raw: &str) -> PyResult<T> {
    serde_json::from_str(raw).map_err(|err| PyValueError::new_err(err.to_string()))
}

fn encode(value: &Value) -> String {
    value.to_string()
}

fn fail(err: String) -> PyErr {
    PyValueError::new_err(err)
}

/// Holds the mutex while a native handle is open. `close` takes the handle out.
struct Live<'a, T> {
    guard: MutexGuard<'a, Option<T>>,
}

impl<T> Deref for Live<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.guard
            .as_ref()
            .expect("native handle was open when the lock was taken")
    }
}

impl<T> DerefMut for Live<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.guard
            .as_mut()
            .expect("native handle was open when the lock was taken")
    }
}

fn live<'a, T>(
    slot: &'a Mutex<Option<T>>,
    poisoned: &'static str,
    closed: &'static str,
) -> PyResult<Live<'a, T>> {
    let guard = slot.lock().map_err(|_| PyValueError::new_err(poisoned))?;
    if guard.is_none() {
        return Err(PyValueError::new_err(closed));
    }
    Ok(Live { guard })
}

fn take_open<T>(slot: &Mutex<Option<T>>, poisoned: &'static str) -> PyResult<Option<T>> {
    let mut guard = slot.lock().map_err(|_| PyValueError::new_err(poisoned))?;
    Ok(guard.take())
}

fn restore_open<T>(slot: &Mutex<Option<T>>, value: T, poisoned: &'static str) -> PyResult<()> {
    let mut guard = slot.lock().map_err(|_| PyValueError::new_err(poisoned))?;
    *guard = Some(value);
    Ok(())
}

#[pyclass]
pub struct NativeStore {
    inner: Mutex<Option<Store>>,
    trace: Mutex<Option<Py<PyAny>>>,
}

#[pymethods]
impl NativeStore {
    #[new]
    fn new(path: &str) -> PyResult<Self> {
        Ok(Self {
            inner: Mutex::new(Some(Store::open(path).map_err(fail)?)),
            trace: Mutex::new(None),
        })
    }

    fn path(&self) -> PyResult<String> {
        Ok(self.lock()?.path().to_string())
    }

    fn schema_version(&self) -> PyResult<i32> {
        self.lock()?.schema_version().map_err(fail)
    }

    fn begin_immediate(&self) -> PyResult<()> {
        self.lock_mut()?.begin_immediate().map_err(fail)
    }

    fn commit(&self) -> PyResult<()> {
        self.lock_mut()?.commit_hold().map_err(fail)
    }

    fn rollback(&self) -> PyResult<()> {
        self.lock_mut()?.rollback_hold().map_err(fail)
    }

    fn save_snapshot(&self, campaign: &str) -> PyResult<String> {
        let campaign: Value = decode(campaign)?;
        self.lock_mut()?.save_snapshot(&campaign).map_err(fail)
    }

    fn load_snapshot(&self, campaign_id: &str) -> PyResult<String> {
        self.lock()?
            .load_snapshot(campaign_id)
            .map(|value| encode(&value))
            .map_err(fail)
    }

    fn campaign_evidence(&self, campaign_id: &str, knower: &str) -> PyResult<Vec<String>> {
        let snapshot = self.lock()?.load_snapshot(campaign_id).map_err(fail)?;
        Ok(crate::graph_mirror::evidence_of_campaign(&snapshot, knower))
    }

    fn begin_read(&self) -> PyResult<()> {
        self.lock_mut()?.begin_read().map_err(fail)
    }

    fn set_trace(&self, callback: Option<Py<PyAny>>) -> PyResult<()> {
        *self
            .trace
            .lock()
            .map_err(|_| PyValueError::new_err("store trace lock poisoned"))? = callback;
        Ok(())
    }

    fn stats_run_summaries(
        &self,
        py: Python<'_>,
        filter: &str,
        grid: bool,
        aggregates: bool,
    ) -> PyResult<String> {
        let filter = RunFilter::from_json(&decode(filter)?).map_err(fail)?;
        self.note_sql(py, "WITH cohort AS (SELECT stats_run_summaries)")?;
        let rows = self
            .lock()?
            .stats_run_summaries(&filter, grid, aggregates)
            .map_err(fail)?;
        Ok(Value::Array(rows).to_string())
    }

    fn stats_pinned_documents(
        &self,
        py: Python<'_>,
        filter: &str,
        first_only: bool,
    ) -> PyResult<String> {
        let filter = RunFilter::from_json(&decode(filter)?).map_err(fail)?;
        self.note_sql(py, "SELECT v.revision, v.document FROM scenario_versions")?;
        self.lock()?
            .stats_pinned_documents(&filter, first_only)
            .map(|value| value.to_string())
            .map_err(fail)
    }

    fn stats_versions(&self, py: Python<'_>, filter: &str) -> PyResult<String> {
        let filter = RunFilter::from_json(&decode(filter)?).map_err(fail)?;
        self.note_sql(py, "WITH plays AS (SELECT stats_versions)")?;
        let rows = self.lock()?.stats_versions(&filter).map_err(fail)?;
        Ok(Value::Array(rows).to_string())
    }

    fn stats_event_types(&self, py: Python<'_>, filter: &str) -> PyResult<String> {
        let filter = RunFilter::from_json(&decode(filter)?).map_err(fail)?;
        self.note_sql(py, "SELECT DISTINCT e.type FROM event_log")?;
        let rows = self.lock()?.stats_event_types(&filter).map_err(fail)?;
        Ok(serde_json::to_string(&rows).unwrap_or_else(|_| "[]".into()))
    }

    fn stats_panel_events(
        &self,
        py: Python<'_>,
        filter: &str,
        types: &str,
        ordered: bool,
    ) -> PyResult<String> {
        let filter = RunFilter::from_json(&decode(filter)?).map_err(fail)?;
        let types: Vec<String> = decode(types)?;
        self.note_sql(py, "SELECT e.campaign_id, e.type, e.payload FROM event_log")?;
        let rows = self
            .lock()?
            .stats_panel_events(&filter, &types, ordered)
            .map_err(fail)?;
        Ok(Value::Array(rows).to_string())
    }

    fn stats_choosers(&self, py: Python<'_>, filter: &str) -> PyResult<String> {
        let filter = RunFilter::from_json(&decode(filter)?).map_err(fail)?;
        self.note_sql(py, "SELECT a.chooser, COUNT(*) AS count FROM action_log")?;
        let rows = self.lock()?.stats_choosers(&filter).map_err(fail)?;
        Ok(Value::Array(rows).to_string())
    }

    fn stats_check_counts(&self, py: Python<'_>, filter: &str) -> PyResult<(i64, i64)> {
        let filter = RunFilter::from_json(&decode(filter)?).map_err(fail)?;
        self.note_sql(py, "SELECT COUNT(CASE WHEN LOWER(r.outcome) FROM roll_log")?;
        self.lock()?.stats_check_counts(&filter).map_err(fail)
    }

    fn stats_cohort_locations(&self, py: Python<'_>, filter: &str) -> PyResult<String> {
        let filter = RunFilter::from_json(&decode(filter)?).map_err(fail)?;
        self.note_sql(py, "SELECT c.id, c.current_location FROM campaigns")?;
        let rows = self.lock()?.stats_cohort_locations(&filter).map_err(fail)?;
        Ok(Value::Array(rows).to_string())
    }

    fn load_metadata(&self, campaign_id: &str) -> PyResult<String> {
        self.lock()?
            .load_metadata(campaign_id)
            .map(|value| encode(&value))
            .map_err(fail)
    }

    fn campaign_head(&self, slot: &str, scenario_id: &str) -> PyResult<Option<String>> {
        self.lock()?.campaign_head(slot, scenario_id).map_err(fail)
    }

    fn set_campaign_head(&self, slot: &str, scenario_id: &str, campaign_id: &str) -> PyResult<()> {
        self.lock_mut()?
            .set_campaign_head(slot, scenario_id, campaign_id)
            .map_err(fail)
    }

    fn read_transcript(&self, campaign_id: &str) -> PyResult<Option<String>> {
        self.lock()?.read_transcript(campaign_id).map_err(fail)
    }

    fn save_transcript(&self, campaign_id: &str, contents: &str) -> PyResult<()> {
        self.lock_mut()?
            .save_transcript(campaign_id, contents)
            .map_err(fail)
    }

    fn load_session_host(&self, campaign_id: &str) -> PyResult<Option<String>> {
        self.lock()?.load_session_host(campaign_id).map_err(fail)
    }

    #[pyo3(signature = (campaign_id, state, crash_after=None))]
    fn save_session_host(
        &self,
        campaign_id: &str,
        state: &str,
        crash_after: Option<&str>,
    ) -> PyResult<()> {
        self.lock_mut()?
            .save_session_host_with_crash(campaign_id, state, crash_after)
            .map_err(fail)
    }

    fn upsert_scenario_version(
        &self,
        scenario_id: &str,
        document: &str,
        source: &str,
        revision: Option<&str>,
    ) -> PyResult<String> {
        let document: Value = decode(document)?;
        self.lock_mut()?
            .upsert_scenario_version(scenario_id, &document, source, revision)
            .map_err(fail)
    }

    fn load_scenario_version(&self, revision: &str) -> PyResult<String> {
        let row = self.lock()?.load_scenario_version(revision).map_err(fail)?;
        Ok(encode(&row.unwrap_or(Value::Null)))
    }

    fn list_scenario_versions(&self, scenario_id: &str) -> PyResult<String> {
        let rows = self
            .lock()?
            .list_scenario_versions(scenario_id)
            .map_err(fail)?;
        Ok(Value::Array(rows).to_string())
    }

    fn seated_command(&self, campaign_id: &str, command_id: &str) -> PyResult<String> {
        let row = self
            .lock()?
            .seated_command(campaign_id, command_id)
            .map_err(fail)?;
        Ok(encode(&row.unwrap_or(Value::Null)))
    }

    fn remember_seated_command(
        &self,
        campaign_id: &str,
        command_id: &str,
        kind: &str,
        digest: &str,
        result: &str,
    ) -> PyResult<()> {
        let result: Value = decode(result)?;
        self.lock_mut()?
            .remember_seated_command(campaign_id, command_id, kind, digest, &result)
            .map_err(fail)
    }

    #[allow(clippy::too_many_arguments)]
    fn append_action(
        &self,
        campaign_id: &str,
        spec: &str,
        ok: bool,
        error: Option<&str>,
        chooser: Option<&str>,
        state: Option<&str>,
        receipt: Option<&str>,
    ) -> PyResult<i64> {
        let spec: Value = decode(spec)?;
        let state = match state {
            Some(raw) => Some(decode::<Value>(raw)?),
            None => None,
        };
        let receipt = match receipt {
            Some(raw) => Some(decode::<Value>(raw)?),
            None => None,
        };
        self.lock_mut()?
            .append_host_action(HostAction {
                campaign_id,
                spec: &spec,
                ok,
                error,
                chooser,
                state: state.as_ref(),
                receipt: receipt.as_ref(),
            })
            .map_err(fail)
    }

    #[allow(clippy::too_many_arguments)]
    #[pyo3(signature = (campaign, spec, ok, error=None, chooser=None, state=None, receipt=None, command_id=None, kind=None, digest=None, result=None, crash_after=None))]
    fn commit_outcome(
        &self,
        campaign: &str,
        spec: &str,
        ok: bool,
        error: Option<&str>,
        chooser: Option<&str>,
        state: Option<&str>,
        receipt: Option<&str>,
        command_id: Option<&str>,
        kind: Option<&str>,
        digest: Option<&str>,
        result: Option<&str>,
        crash_after: Option<&str>,
    ) -> PyResult<i64> {
        let campaign: Value = decode(campaign)?;
        let spec: Value = decode(spec)?;
        let state = match state {
            Some(raw) => Some(decode::<Value>(raw)?),
            None => None,
        };
        let receipt = match receipt {
            Some(raw) => Some(decode::<Value>(raw)?),
            None => None,
        };
        let result = match result {
            Some(raw) => Some(decode::<Value>(raw)?),
            None => None,
        };
        let campaign_id = campaign
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let identity = match (command_id, digest, result.as_ref()) {
            (Some(command_id), Some(digest), Some(result)) if !command_id.is_empty() => {
                Some(SeatedIdentity {
                    campaign_id: &campaign_id,
                    command_id,
                    kind: kind.unwrap_or(""),
                    digest,
                    result,
                })
            }
            _ => None,
        };
        self.lock_mut()?
            .commit_host_outcome_with_identity(
                &campaign,
                HostAction {
                    campaign_id: &campaign_id,
                    spec: &spec,
                    ok,
                    error,
                    chooser,
                    state: state.as_ref(),
                    receipt: receipt.as_ref(),
                },
                identity,
                crash_after,
            )
            .map_err(fail)
    }

    #[allow(clippy::too_many_arguments)]
    #[pyo3(signature = (campaign_id, spec, ok, error=None, chooser=None, state=None, receipt=None, command_id=None, kind=None, digest=None, result=None, crash_after=None))]
    fn commit_receipt(
        &self,
        campaign_id: &str,
        spec: &str,
        ok: bool,
        error: Option<&str>,
        chooser: Option<&str>,
        state: Option<&str>,
        receipt: Option<&str>,
        command_id: Option<&str>,
        kind: Option<&str>,
        digest: Option<&str>,
        result: Option<&str>,
        crash_after: Option<&str>,
    ) -> PyResult<i64> {
        let spec: Value = decode(spec)?;
        let state = match state {
            Some(raw) => Some(decode::<Value>(raw)?),
            None => None,
        };
        let receipt = match receipt {
            Some(raw) => Some(decode::<Value>(raw)?),
            None => None,
        };
        let result = match result {
            Some(raw) => Some(decode::<Value>(raw)?),
            None => None,
        };
        let identity = match (command_id, digest, result.as_ref()) {
            (Some(command_id), Some(digest), Some(result)) if !command_id.is_empty() => {
                Some(SeatedIdentity {
                    campaign_id,
                    command_id,
                    kind: kind.unwrap_or(""),
                    digest,
                    result,
                })
            }
            _ => None,
        };
        self.lock_mut()?
            .commit_receipt_and_identity(
                HostAction {
                    campaign_id,
                    spec: &spec,
                    ok,
                    error,
                    chooser,
                    state: state.as_ref(),
                    receipt: receipt.as_ref(),
                },
                identity,
                crash_after,
            )
            .map_err(fail)
    }

    fn load_action_log(&self, campaign_id: &str) -> PyResult<String> {
        let rows = self.lock()?.load_action_log(campaign_id).map_err(fail)?;
        Ok(Value::Array(rows).to_string())
    }

    fn event_rows(&self, campaign_id: &str) -> PyResult<String> {
        let rows = self.lock()?.event_rows(campaign_id).map_err(fail)?;
        Ok(Value::Array(rows).to_string())
    }

    fn roll_rows(&self, campaign_id: &str) -> PyResult<String> {
        let rows = self.lock()?.roll_rows(campaign_id).map_err(fail)?;
        Ok(Value::Array(rows).to_string())
    }

    fn backup_to(&self, dest_path: &str) -> PyResult<i32> {
        self.lock()?.backup_to(dest_path).map_err(fail)
    }

    fn execute(&self, sql: &str, params: &str) -> PyResult<String> {
        let params: Vec<Value> = if params.trim().is_empty() {
            Vec::new()
        } else {
            decode(params)?
        };
        self.lock()?
            .execute_sql(sql, &params)
            .map(|value| encode(&value))
            .map_err(fail)
    }

    fn executescript(&self, sql: &str) -> PyResult<()> {
        self.lock()?.execute_script(sql).map_err(fail)
    }

    fn rewrite_action_state(&self, campaign_id: &str, seq: i64, state: &str) -> PyResult<()> {
        let state: Value = decode(state)?;
        self.lock_mut()?
            .rewrite_action_state(campaign_id, seq, &state)
            .map_err(fail)
    }

    #[allow(clippy::too_many_arguments)]
    #[pyo3(signature = (campaign_id, seq, spec, state=None, receipt=None, command_id=None, kind=None, digest=None, result=None, crash_after=None))]
    fn finish_waiting_step(
        &self,
        campaign_id: &str,
        seq: i64,
        spec: &str,
        state: Option<&str>,
        receipt: Option<&str>,
        command_id: Option<&str>,
        kind: Option<&str>,
        digest: Option<&str>,
        result: Option<&str>,
        crash_after: Option<&str>,
    ) -> PyResult<()> {
        let spec: Value = decode(spec)?;
        let state = match state {
            Some(raw) => Some(decode::<Value>(raw)?),
            None => None,
        };
        let receipt = match receipt {
            Some(raw) => Some(decode::<Value>(raw)?),
            None => None,
        };
        let result = match result {
            Some(raw) => Some(decode::<Value>(raw)?),
            None => None,
        };
        let identity = match (command_id, digest, result.as_ref()) {
            (Some(command_id), Some(digest), Some(result)) if !command_id.is_empty() => {
                Some(SeatedIdentity {
                    campaign_id,
                    command_id,
                    kind: kind.unwrap_or(""),
                    digest,
                    result,
                })
            }
            _ => None,
        };
        self.lock_mut()?
            .finish_waiting_step_with_crash(
                campaign_id,
                seq,
                &spec,
                state.as_ref(),
                receipt.as_ref(),
                identity,
                crash_after,
            )
            .map_err(fail)
    }

    fn install_abort_trigger(&self, table: &str, message: &str) -> PyResult<()> {
        self.lock_mut()?
            .install_abort_trigger(table, message)
            .map_err(fail)
    }

    fn import_campaign(&self, campaign: &str) -> PyResult<String> {
        let campaign: Value = decode(campaign)?;
        self.lock_mut()?.import_campaign(&campaign).map_err(fail)
    }

    fn pin_plan(&self, published: &str, scenario_digest: &str) -> PyResult<()> {
        let published: Value = decode(published)?;
        self.lock_mut()?
            .pin_plan(&published, scenario_digest)
            .map_err(fail)
    }

    fn commit_campaign_segment(
        &self,
        campaign_id: &str,
        session_row: &str,
        command_row: &str,
        events: &str,
        crash: bool,
    ) -> PyResult<String> {
        let session_row: Value = decode(session_row)?;
        let command_row: Value = decode(command_row)?;
        let events: Value = decode(events)?;
        let rows = events.as_array().cloned().unwrap_or_default();
        self.lock_mut()?
            .commit_campaign_segment(campaign_id, &session_row, &command_row, &rows, crash)
            .map_err(fail)
    }

    fn archive_put_plan(&self, published: &str) -> PyResult<()> {
        let published: Value = decode(published)?;
        self.lock_mut()?.archive_put_plan(&published).map_err(fail)
    }

    fn archive_plan_document(&self, digest: &str) -> PyResult<String> {
        let row = self.lock()?.archive_plan_document(digest).map_err(fail)?;
        Ok(encode(&row.unwrap_or(Value::Null)))
    }

    fn archive_note_command(&self, campaign_id: &str, command_row: &str) -> PyResult<()> {
        let command_row: Value = decode(command_row)?;
        self.lock_mut()?
            .archive_note_command(campaign_id, &command_row)
            .map_err(fail)
    }

    fn archive_command(&self, campaign_id: &str, command_id: &str) -> PyResult<String> {
        let row = self
            .lock()?
            .archive_command(campaign_id, command_id)
            .map_err(fail)?;
        Ok(encode(&row.unwrap_or(Value::Null)))
    }

    fn archive_session(&self, campaign_id: &str) -> PyResult<String> {
        let row = self.lock()?.archive_session(campaign_id).map_err(fail)?;
        Ok(encode(&row.unwrap_or(Value::Null)))
    }

    fn archive_events(&self, campaign_id: &str, seq: i64) -> PyResult<String> {
        let rows = self
            .lock()?
            .archive_events(campaign_id, seq)
            .map_err(fail)?;
        Ok(Value::Array(rows).to_string())
    }

    fn archive_commands_of_kind(&self, campaign_id: &str, kind: &str) -> PyResult<String> {
        let rows = self
            .lock()?
            .archive_commands_of_kind(campaign_id, kind)
            .map_err(fail)?;
        Ok(Value::Array(rows).to_string())
    }

    fn campaign_seed(&self, campaign_id: &str) -> PyResult<Option<i64>> {
        self.lock()?.campaign_seed(campaign_id).map_err(fail)
    }

    fn archive_seed_session(
        &self,
        campaign_id: &str,
        digest: &str,
        executor: &str,
        budgets: &str,
    ) -> PyResult<()> {
        let budgets: Value = decode(budgets)?;
        self.lock_mut()?
            .archive_seed_session(campaign_id, digest, executor, &budgets)
            .map_err(fail)
    }

    fn archive_put_session(&self, campaign_id: &str, session_row: &str) -> PyResult<()> {
        let session_row: Value = decode(session_row)?;
        self.lock_mut()?
            .archive_put_session(campaign_id, &session_row)
            .map_err(fail)
    }

    fn archive_commit_turn(
        &self,
        campaign_id: &str,
        session_row: &str,
        command_row: &str,
        events: &str,
        pending: Option<&str>,
        crash: bool,
    ) -> PyResult<()> {
        let session_row: Value = decode(session_row)?;
        let command_row: Value = decode(command_row)?;
        let events: Value = decode(events)?;
        let rows = events.as_array().cloned().unwrap_or_default();
        let pending = match pending {
            Some(raw) => Some(decode::<Value>(raw)?),
            None => None,
        };
        self.lock_mut()?
            .archive_commit_turn(
                campaign_id,
                &session_row,
                &command_row,
                &rows,
                pending.as_ref(),
                crash,
            )
            .map_err(fail)
    }

    fn archive_acknowledge(&self, event_id: &str, sink: &str) -> PyResult<String> {
        self.lock_mut()?
            .archive_acknowledge(event_id, sink)
            .map_err(fail)
    }

    fn archive_counts(&self) -> PyResult<String> {
        self.lock()?
            .archive_counts()
            .map(|value| encode(&value))
            .map_err(fail)
    }

    fn close(&self) -> PyResult<()> {
        let mut slot = self
            .inner
            .lock()
            .map_err(|_| PyValueError::new_err("store lock poisoned"))?;
        if let Some(store) = slot.as_ref() {
            Self::check_writer(store)?;
        }
        let Some(store) = slot.take() else {
            return Ok(());
        };
        match store.close() {
            Ok(()) => Ok(()),
            Err(failed) => {
                let (store, err) = *failed;
                *slot = Some(store);
                Err(fail(err))
            }
        }
    }
}

impl NativeStore {
    // The mutex protects one call. A held transaction spans multiple calls,
    // including reads that must never expose an uncommitted receipt to a peer.
    fn check_writer(store: &Store) -> PyResult<()> {
        if store
            .writer
            .is_some_and(|id| id != std::thread::current().id())
        {
            return Err(PyValueError::new_err(
                "store transaction belongs to another thread",
            ));
        }
        Ok(())
    }

    fn lock(&self) -> PyResult<Live<'_, Store>> {
        let store = live(&self.inner, "store lock poisoned", "store is closed")?;
        Self::check_writer(&store)?;
        Ok(store)
    }

    fn lock_mut(&self) -> PyResult<Live<'_, Store>> {
        self.lock()
    }

    fn note_sql(&self, py: Python<'_>, sql: &str) -> PyResult<()> {
        let callback = self
            .trace
            .lock()
            .map_err(|_| PyValueError::new_err("store trace lock poisoned"))?
            .as_ref()
            .map(|item| item.clone_ref(py));
        if let Some(callback) = callback {
            callback.call1(py, (sql,))?;
        }
        Ok(())
    }
}

#[pyclass]
pub struct NativeArchive {
    inner: Mutex<Option<Archive>>,
}

#[pymethods]
impl NativeArchive {
    #[new]
    fn new(path: &str) -> PyResult<Self> {
        Ok(Self {
            inner: Mutex::new(Some(Archive::open(path).map_err(fail)?)),
        })
    }

    fn path(&self) -> PyResult<String> {
        Ok(self.lock()?.path().to_string())
    }

    fn put_plan(&self, published: &str) -> PyResult<()> {
        let published: Value = decode(published)?;
        self.lock_mut()?.put_plan(&published).map_err(fail)
    }

    fn plan_document(&self, digest: &str) -> PyResult<String> {
        let row = self.lock()?.plan_document(digest).map_err(fail)?;
        Ok(encode(&row.unwrap_or(Value::Null)))
    }

    fn note_command(&self, campaign_id: &str, command_row: &str) -> PyResult<()> {
        let command_row: Value = decode(command_row)?;
        self.lock_mut()?
            .note_command(campaign_id, &command_row)
            .map_err(fail)
    }

    fn command(&self, campaign_id: &str, command_id: &str) -> PyResult<String> {
        let row = self
            .lock()?
            .command(campaign_id, command_id)
            .map_err(fail)?;
        Ok(encode(&row.unwrap_or(Value::Null)))
    }

    fn session(&self, campaign_id: &str) -> PyResult<String> {
        let row = self.lock()?.session(campaign_id).map_err(fail)?;
        Ok(encode(&row.unwrap_or(Value::Null)))
    }

    fn events(&self, campaign_id: &str, seq: i64) -> PyResult<String> {
        let rows = self.lock()?.events(campaign_id, seq).map_err(fail)?;
        Ok(Value::Array(rows).to_string())
    }

    fn commands_of_kind(&self, campaign_id: &str, kind: &str) -> PyResult<String> {
        let rows = self
            .lock()?
            .commands_of_kind(campaign_id, kind)
            .map_err(fail)?;
        Ok(Value::Array(rows).to_string())
    }

    fn stored_executor(&self, campaign_id: &str) -> PyResult<Option<String>> {
        self.lock()?.stored_executor(campaign_id).map_err(fail)
    }

    fn commit_turn(
        &self,
        campaign_id: &str,
        session_row: &str,
        command_row: &str,
        events: &str,
        pending: Option<&str>,
        crash: bool,
    ) -> PyResult<()> {
        let session_row: Value = decode(session_row)?;
        let command_row: Value = decode(command_row)?;
        let events: Value = decode(events)?;
        let rows = events.as_array().cloned().unwrap_or_default();
        let pending = match pending {
            Some(raw) => Some(decode::<Value>(raw)?),
            None => None,
        };
        self.lock_mut()?
            .commit_turn(
                campaign_id,
                &session_row,
                &command_row,
                &rows,
                pending.as_ref(),
                crash,
            )
            .map_err(fail)
    }

    fn acknowledge(&self, event_id: &str, sink: &str) -> PyResult<String> {
        self.lock_mut()?.acknowledge(event_id, sink).map_err(fail)
    }

    fn counts(&self) -> PyResult<String> {
        self.lock()?
            .counts()
            .map(|value| encode(&value))
            .map_err(fail)
    }

    fn execute(&self, sql: &str, params: &str) -> PyResult<String> {
        let params: Vec<Value> = if params.trim().is_empty() {
            Vec::new()
        } else {
            decode(params)?
        };
        let archive = self.lock()?;
        crate::host_store::execute_archive_sql(archive_connection(&archive), sql, &params)
            .map(|value| encode(&value))
            .map_err(fail)
    }

    fn executescript(&self, sql: &str) -> PyResult<()> {
        crate::host_store::refuse_archive_script(sql).map_err(fail)
    }

    fn put_session(&self, campaign_id: &str, session_row: &str) -> PyResult<()> {
        let session_row: Value = decode(session_row)?;
        self.lock_mut()?
            .put_session(campaign_id, &session_row)
            .map_err(fail)
    }

    fn seed_session(
        &self,
        campaign_id: &str,
        digest: &str,
        executor: &str,
        budgets: &str,
    ) -> PyResult<()> {
        let budgets: Value = decode(budgets)?;
        self.lock_mut()?
            .seed_session(campaign_id, digest, executor, &budgets)
            .map_err(fail)
    }

    fn begin_immediate(&self) -> PyResult<()> {
        archive_connection(&*self.lock()?)
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(|err| fail(err.to_string()))
    }

    fn commit(&self) -> PyResult<()> {
        archive_connection(&*self.lock()?)
            .execute_batch("COMMIT")
            .map_err(|err| fail(err.to_string()))
    }

    fn rollback(&self) -> PyResult<()> {
        archive_connection(&*self.lock()?)
            .execute_batch("ROLLBACK")
            .map_err(|err| fail(err.to_string()))
    }

    fn close(&self) -> PyResult<()> {
        let Some(archive) = take_open(&self.inner, "archive lock poisoned")? else {
            return Ok(());
        };
        match archive.close() {
            Ok(()) => Ok(()),
            Err(failed) => {
                let (archive, err) = *failed;
                restore_open(&self.inner, archive, "archive lock poisoned")?;
                Err(fail(err))
            }
        }
    }
}

impl NativeArchive {
    fn lock(&self) -> PyResult<Live<'_, Archive>> {
        live(&self.inner, "archive lock poisoned", "archive is closed")
    }

    fn lock_mut(&self) -> PyResult<Live<'_, Archive>> {
        self.lock()
    }
}

fn archive_connection(archive: &Archive) -> &rusqlite::Connection {
    archive.connection()
}

#[pyclass]
pub struct NativeGraphMirror {
    inner: Mutex<Option<crate::graph_mirror::SqliteGraphMirror>>,
}

#[pymethods]
impl NativeGraphMirror {
    #[new]
    fn new(path: &str) -> PyResult<Self> {
        Ok(Self {
            inner: Mutex::new(Some(
                crate::graph_mirror::SqliteGraphMirror::open(path).map_err(fail)?,
            )),
        })
    }

    #[getter]
    fn ok(&self) -> bool {
        true
    }

    #[getter]
    fn last_sync_mode(&self) -> PyResult<String> {
        Ok(self.lock()?.last_sync_mode.clone())
    }

    #[getter]
    fn replace_count(&self) -> PyResult<u64> {
        Ok(self.lock()?.replace_count)
    }

    #[getter]
    fn incremental_count(&self) -> PyResult<u64> {
        Ok(self.lock()?.incremental_count)
    }

    fn sync_campaign(&self, campaign: &str, force: bool) -> PyResult<String> {
        let campaign: Value = decode(campaign)?;
        self.lock_mut()?
            .sync_campaign_json(&campaign, force)
            .map_err(fail)
    }

    fn replace_campaign(&self, campaign: &str) -> PyResult<()> {
        let campaign: Value = decode(campaign)?;
        self.lock_mut()?
            .replace_campaign_json(&campaign)
            .map_err(fail)
    }

    fn record_utterance(&self, campaign_id: &str, utterance: &str) -> PyResult<()> {
        let utterance: Value = decode(utterance)?;
        self.lock_mut()?
            .record_utterance(campaign_id, &utterance)
            .map_err(fail)
    }

    fn evidence(&self, campaign_id: &str, knower: &str) -> PyResult<Vec<String>> {
        self.lock()?.evidence(campaign_id, knower).map_err(fail)
    }

    fn npc_may_say(&self, campaign_id: &str, npc_id: &str) -> PyResult<Vec<String>> {
        self.lock()?.npc_may_say(campaign_id, npc_id).map_err(fail)
    }

    fn entity_ids_by_kind(&self, campaign_id: &str, kind: &str) -> PyResult<Vec<String>> {
        self.lock()?
            .entity_ids_by_kind(campaign_id, kind)
            .map_err(fail)
    }

    fn event_ids(&self, campaign_id: &str, kind: Option<&str>) -> PyResult<Vec<String>> {
        self.lock()?.event_ids(campaign_id, kind).map_err(fail)
    }

    fn play_event_entity_ids(&self, campaign_id: &str) -> PyResult<Vec<String>> {
        self.lock()?
            .play_event_entity_ids(campaign_id)
            .map_err(fail)
    }

    fn protocol_event_entity_ids(&self, campaign_id: &str, last_n: usize) -> PyResult<Vec<String>> {
        self.lock()?
            .protocol_event_entity_ids(campaign_id, last_n)
            .map_err(fail)
    }

    fn utterance_ids(&self, campaign_id: &str) -> PyResult<Vec<String>> {
        self.lock()?.utterance_ids(campaign_id).map_err(fail)
    }

    fn utterance_texts(&self, campaign_id: &str) -> PyResult<Vec<String>> {
        self.lock()?.utterance_texts(campaign_id).map_err(fail)
    }

    fn quorum_warrant_ids(&self, campaign_id: &str) -> PyResult<Vec<String>> {
        self.lock()?.quorum_warrant_ids(campaign_id).map_err(fail)
    }

    fn frame_warrant_ids(&self, campaign_id: &str) -> PyResult<Vec<String>> {
        self.lock()?.frame_warrant_ids(campaign_id).map_err(fail)
    }

    fn edge_pairs(&self, campaign_id: &str, relation: &str) -> PyResult<Vec<(String, String)>> {
        self.lock()?.edge_pairs(campaign_id, relation).map_err(fail)
    }

    fn backup_to(&self, path: &str) -> PyResult<bool> {
        self.lock()?.backup_to(path).map_err(fail)
    }

    fn close(&self) -> PyResult<()> {
        let Some(mirror) = take_open(&self.inner, "graph mirror lock poisoned")? else {
            return Ok(());
        };
        match mirror.close() {
            Ok(()) => Ok(()),
            Err(failed) => {
                let (mirror, err) = *failed;
                restore_open(&self.inner, mirror, "graph mirror lock poisoned")?;
                Err(fail(err))
            }
        }
    }
}

impl NativeGraphMirror {
    fn lock(&self) -> PyResult<Live<'_, crate::graph_mirror::SqliteGraphMirror>> {
        live(
            &self.inner,
            "graph mirror lock poisoned",
            "graph mirror is closed",
        )
    }

    fn lock_mut(&self) -> PyResult<Live<'_, crate::graph_mirror::SqliteGraphMirror>> {
        self.lock()
    }
}
