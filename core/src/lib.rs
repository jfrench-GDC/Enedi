//! In-process authoring compiler. Rehearsal walks an authoring case and the
//! executor walks a campaign procedure. A check's margin is [`resolution`].
#[cfg(not(target_arch = "wasm32"))]
pub mod archive;
#[cfg(not(target_arch = "wasm32"))]
pub mod asset_file;
pub mod assist;
#[cfg(not(target_arch = "wasm32"))]
mod book_history;
pub mod book_plan;
#[cfg(not(target_arch = "wasm32"))]
mod book_playtest;
#[cfg(not(target_arch = "wasm32"))]
pub mod campaign_backup;
#[cfg(not(target_arch = "wasm32"))]
pub mod catalogue_play;
mod catalogues;
pub mod character_brief;
pub mod checks;
pub mod clocks;
mod compiler;
#[cfg(not(target_arch = "wasm32"))]
mod connections;
pub mod content;
pub mod creation_plan;
#[cfg(not(target_arch = "wasm32"))]
pub mod desk_voice;
pub mod disclosure;
pub mod document;
pub mod evidence_walk;
pub mod executor;
pub mod frame;
#[cfg(not(target_arch = "wasm32"))]
pub mod game_files;
#[cfg(not(target_arch = "wasm32"))]
pub mod gm_context;
#[cfg(not(target_arch = "wasm32"))]
pub mod gm_desk;
mod gm_hand;
#[cfg(not(target_arch = "wasm32"))]
mod gm_words;
#[cfg(not(target_arch = "wasm32"))]
pub mod graph_mirror;
#[cfg(not(target_arch = "wasm32"))]
pub mod host_http;
#[cfg(not(target_arch = "wasm32"))]
pub mod host_store;
pub mod input_sources;
pub mod journeys;
pub mod kernel;
pub mod kernel_document;
pub mod knowledge;
pub mod library;
pub mod media;
pub mod migration;
#[cfg(not(target_arch = "wasm32"))]
pub mod mirror;
pub mod model;
#[cfg(not(target_arch = "wasm32"))]
pub mod native_desk;
#[cfg(not(target_arch = "wasm32"))]
pub mod native_host;
pub mod offers;
pub mod own_creation;
pub mod pack;
pub mod pack_harvest;
#[cfg(not(target_arch = "wasm32"))]
pub mod pack_launch;
pub mod packages;
pub mod past_commands;
pub mod piles;
mod place_sounds;
pub mod platform;
pub mod procedure_diagnose;
pub mod protocol;
pub mod provider;
#[cfg(feature = "python")]
mod python_persist;
pub mod rehearsal;
pub(crate) mod remembered;
pub mod replay;
pub mod resolution;
pub mod rule_words;
#[cfg(not(target_arch = "wasm32"))]
pub mod rules_file;
pub mod scenario_check;
pub mod scenario_edit;
pub mod scenario_file;
pub mod scenario_play;
#[cfg(not(target_arch = "wasm32"))]
pub mod scenario_seed;
pub mod scene_graph;
pub mod seat_view;
pub mod session_host;
pub mod sheet;
pub mod source;
mod staged;
#[cfg(not(target_arch = "wasm32"))]
pub mod stats;
#[cfg(not(target_arch = "wasm32"))]
pub mod store;
pub mod story_beat;
mod symbol_dice;
#[cfg(not(target_arch = "wasm32"))]
pub mod table_ai;
#[cfg(not(target_arch = "wasm32"))]
pub mod table_cli;
mod table_facts;
#[cfg(not(target_arch = "wasm32"))]
pub mod table_host;
pub mod try_it;
#[cfg(not(target_arch = "wasm32"))]
pub mod typed_line;
pub mod voice;
pub mod wav;
pub mod wave3;
pub mod yaml_out;
pub use compiler::{compile, Report};
use model::Ruleset;
pub use model::AUTHORING_FORMAT;
use serde_json::{json, Value};

/// Every field is classified by its owning subdocument. Only rules and the
/// format version enter the digest. No string-pattern checks on field names.
pub fn schema() -> Value {
    fn mark(x: &mut Value, role: &str) {
        if let Some(props) = x.get_mut("properties").and_then(Value::as_object_mut) {
            for v in props.values_mut() {
                v["x-enedi-role"] = json!(role);
            }
        }
        match x {
            Value::Object(m) => {
                for c in m.values_mut() {
                    mark(c, role)
                }
            }
            Value::Array(a) => {
                for c in a {
                    mark(c, role)
                }
            }
            _ => {}
        }
    }
    let mut s = serde_json::to_value(schemars::schema_for!(Ruleset)).unwrap();
    mark(&mut s, "executable");
    s["properties"]["presentation"]["x-enedi-role"] = json!("presentation");
    for key in ["Presentation", "Panel"] {
        mark(&mut s["$defs"][key], "presentation")
    }
    s
}

/// Missing or non-`authoring_v2` format is a compile diagnostic. Other parse
/// failures stay serde errors. The diagnostic object is `{path, code, message}`.
fn unknown_format(value: &Value) -> Option<Report> {
    if value.get("format").and_then(Value::as_str) == Some(AUTHORING_FORMAT) {
        return None;
    }
    let message = match value.get("format") {
        None => format!("missing format; expected {AUTHORING_FORMAT}"),
        Some(found) => format!("unknown format {found}; expected {AUTHORING_FORMAT}"),
    };
    let mut report = Report::default();
    report.diagnostics.push(compiler::Diagnostic {
        path: "/format".into(),
        code: "UNKNOWN_FORMAT",
        message,
    });
    Some(report)
}

pub fn compile_json(source: &str) -> Result<String, serde_json::Error> {
    let value: Value = serde_json::from_str(source)?;
    if let Some(report) = unknown_format(&value) {
        return serde_json::to_string(&report);
    }
    let doc: Ruleset = serde_json::from_value(value)?;
    serde_json::to_string(&compile(&doc))
}

#[cfg(feature = "python")]
mod python {
    use super::*;
    use pyo3::{exceptions::PyValueError, prelude::*, types::PyBytes};

    #[pyfunction]
    fn compile_authoring(source: &str) -> PyResult<String> {
        compile_json(source).map_err(|e| PyValueError::new_err(e.to_string()))
    }
    #[pyfunction]
    fn authoring_schema() -> String {
        schema().to_string()
    }
    #[pyfunction]
    fn import_content(source: &str) -> String {
        content::import_content(source)
    }
    #[pyfunction]
    fn import_saved(source: &str) -> String {
        content::import_saved(source)
    }
    #[pyfunction]
    fn export_saved(document: &str, encoding: &str) -> String {
        content::export_saved(document, encoding)
    }
    #[pyfunction]
    fn import_scenario(source: &str) -> String {
        content::import_scenario(source)
    }
    #[pyfunction]
    fn import_scenario_file(path: &str) -> String {
        content::import_scenario_file(path)
    }
    #[pyfunction]
    fn export_scenario(document: &str, encoding: &str) -> String {
        content::export_scenario(document, encoding)
    }
    #[pyfunction]
    fn knowledge_project(document: &str, seat: &str, who: &str) -> PyResult<String> {
        let value: Value =
            serde_json::from_str(document).map_err(|err| PyValueError::new_err(err.to_string()))?;
        Ok(knowledge::project(&value, seat, who).to_string())
    }
    /// Apply one action to a saved catalogue campaign. See `catalogue_play::act`.
    #[pyfunction]
    fn play_catalogue(request: &str) -> PyResult<String> {
        let request: Value =
            serde_json::from_str(request).map_err(|err| PyValueError::new_err(err.to_string()))?;
        Ok(crate::catalogue_play::act(request).to_string())
    }
    /// Answer one Stats command, as Studio asks it. See `stats::query`.
    #[pyfunction]
    fn stats_query(db: &str, root: &str, args: Vec<String>) -> PyResult<String> {
        let answer = crate::stats::query(db, root, &args).map_err(PyValueError::new_err)?;
        Ok(answer.unwrap_or(Value::Null).to_string())
    }
    #[pyfunction]
    fn extract_pdf_text(path: &str, max_chars: usize) -> String {
        pack::extract_pdf_text(path, max_chars)
    }
    #[pyfunction]
    fn classify_pack_path(rel: &str) -> String {
        pack::classify_path(rel)
    }
    #[pyfunction]
    fn create_scenario_file(
        scenarios_dir: &str,
        scenario_id: &str,
        title: &str,
        ruleset: &str,
        rulesets_dir: &str,
    ) -> String {
        crate::pack_launch::create_scenario(
            scenarios_dir,
            scenario_id,
            title,
            ruleset,
            rulesets_dir,
        )
    }
    #[pyfunction]
    fn scan_pack(request: &str) -> String {
        crate::pack_launch::scan_pack(request)
    }
    #[pyfunction]
    fn save_pack_queue(request: &str) -> String {
        crate::pack_launch::save_queue(request)
    }
    #[pyfunction]
    fn rules_shelf(root: &str) -> String {
        crate::rules_file::shelf(std::path::Path::new(root)).to_string()
    }

    /// `error` is set when nothing was saved.
    #[pyfunction]
    fn rules_save(root: &str, body: &str) -> String {
        serde_json::from_str(body)
            .map_err(|err| err.to_string())
            .and_then(|body| crate::rules_file::save(std::path::Path::new(root), &body))
            .unwrap_or_else(|error| json!({ "error": error }))
            .to_string()
    }

    /// `error` is set when nothing was removed.
    #[pyfunction]
    fn rules_remove(root: &str, body: &str) -> String {
        serde_json::from_str(body)
            .map_err(|err| err.to_string())
            .and_then(|body| crate::rules_file::remove(std::path::Path::new(root), &body))
            .unwrap_or_else(|error| json!({ "error": error }))
            .to_string()
    }

    #[pyfunction]
    fn asset_index(root: &str) -> String {
        crate::asset_file::index(std::path::Path::new(root)).to_string()
    }

    /// The status, type, headers and bytes a host answers with.
    type AssetPart<'py> = (
        u16,
        &'static str,
        Vec<(String, String)>,
        Bound<'py, PyBytes>,
    );

    #[pyfunction]
    fn asset_part<'py>(
        py: Python<'py>,
        root: &str,
        path: &str,
        range: &str,
    ) -> PyResult<AssetPart<'py>> {
        crate::asset_file::part(std::path::Path::new(root), path, range)
            .map(|part| {
                let body = PyBytes::new(py, &part.body);
                (part.status, part.content_type, part.headers, body)
            })
            .map_err(PyValueError::new_err)
    }

    /// `error` is set when nothing was saved.
    #[pyfunction]
    fn asset_save(root: &str, path: &str, bytes: &[u8]) -> String {
        crate::asset_file::save(std::path::Path::new(root), path, bytes)
            .unwrap_or_else(|error| json!({ "error": error }))
            .to_string()
    }

    /// `error` is set when nothing was copied.
    #[pyfunction]
    fn asset_copy(root: &str, body: &str) -> String {
        serde_json::from_str(body)
            .map_err(|err| err.to_string())
            .and_then(|body| crate::asset_file::copy(std::path::Path::new(root), &body))
            .unwrap_or_else(|error| json!({ "error": error }))
            .to_string()
    }

    /// `error` is set when nothing was removed.
    #[pyfunction]
    fn asset_remove(root: &str, body: &str) -> String {
        serde_json::from_str(body)
            .map_err(|err| err.to_string())
            .and_then(|body| crate::asset_file::remove(std::path::Path::new(root), &body))
            .unwrap_or_else(|error| json!({ "error": error }))
            .to_string()
    }

    /// `error` is set when nothing was removed.
    #[pyfunction]
    fn scenario_remove(root: &str, body: &str) -> String {
        serde_json::from_str(body)
            .map_err(|err| err.to_string())
            .and_then(|body| crate::scenario_file::remove(std::path::Path::new(root), &body))
            .unwrap_or_else(|error| json!({ "error": error }))
            .to_string()
    }

    #[pyfunction]
    fn scenario_shelf(root: &str) -> String {
        crate::scenario_file::shelf(std::path::Path::new(root)).to_string()
    }

    /// `error` is set when the library refused.
    #[pyfunction]
    fn scenario_open(root: &str, name: &str) -> String {
        crate::scenario_file::open(std::path::Path::new(root), name)
            .unwrap_or_else(|error| json!({ "error": error }))
            .to_string()
    }

    /// `error` is set when nothing was copied.
    #[pyfunction]
    fn scenario_copy(root: &str, body: &str) -> String {
        serde_json::from_str(body)
            .map_err(|err| err.to_string())
            .and_then(|body| crate::scenario_file::copy(std::path::Path::new(root), &body))
            .unwrap_or_else(|error| json!({ "error": error }))
            .to_string()
    }

    /// `error` is set when nothing was imported.
    #[pyfunction]
    fn scenario_import(root: &str, body: &str) -> String {
        serde_json::from_str(body)
            .map_err(|err| err.to_string())
            .and_then(|body| crate::scenario_file::import(std::path::Path::new(root), &body))
            .unwrap_or_else(|error| json!({ "error": error }))
            .to_string()
    }

    /// `error` is set when nothing was saved.
    #[pyfunction]
    fn scenario_save(root: &str, body: &str) -> String {
        serde_json::from_str(body)
            .map_err(|err| err.to_string())
            .and_then(|body| crate::scenario_file::save(std::path::Path::new(root), &body))
            .unwrap_or_else(|error| json!({ "error": error }))
            .to_string()
    }

    #[pyfunction]
    fn commit_pack(request: &str) -> String {
        crate::pack_launch::commit_pack(request)
    }
    #[pyfunction]
    fn round_trip(source: &str) -> PyResult<String> {
        serde_json::from_str::<Ruleset>(source)
            .and_then(|v| serde_json::to_string(&v))
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }
    fn decode<T: serde::de::DeserializeOwned>(raw: &str) -> PyResult<T> {
        serde_json::from_str(raw).map_err(|e| PyValueError::new_err(e.to_string()))
    }
    #[pyfunction]
    fn rehearse_authoring(source: &str, case: &str) -> PyResult<String> {
        rehearsal::rehearse(&decode(source)?, decode(case)?)
            .map(|v| v.to_string())
            .map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn compile_bundle(source: &str) -> PyResult<String> {
        let value: Value = decode(source)?;
        Ok(document::compile_bundle(&value).to_string())
    }
    #[pyfunction]
    fn host_plan(source: &str) -> PyResult<String> {
        let value: Value = decode(source)?;
        Ok(document::host_plan(&value).to_string())
    }
    #[pyfunction]
    fn margin(total: i64, against: i64) -> PyResult<i64> {
        resolution::margin(total, against).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn succeeds(margin: i64) -> bool {
        resolution::succeeds(margin)
    }
    #[pyfunction]
    fn can_afford(have: i64, need: i64, low: i64) -> bool {
        resolution::can_afford(have, need, low)
    }
    #[pyfunction]
    fn checked_add(left: i64, right: i64) -> Option<i64> {
        resolution::checked_add(left, right)
    }
    /// Where each chosen number source is missing or wrong, as editor paths.
    #[pyfunction]
    fn input_faults(source: &str) -> PyResult<String> {
        let rows: Vec<Value> = procedure_diagnose::input_sources(&decode(source)?)
            .into_iter()
            .map(|row| serde_json::json!({"path": row.path, "message": row.message}))
            .collect();
        Ok(Value::from(rows).to_string())
    }
    /// Steps that keep a player action from ever being offered, as editor paths.
    #[pyfunction]
    fn unplayable(source: &str) -> PyResult<String> {
        let rows: Vec<Value> = procedure_diagnose::unplayable(&decode(source)?)
            .into_iter()
            .map(|row| serde_json::json!({"path": row.path, "message": row.message}))
            .collect();
        Ok(Value::from(rows).to_string())
    }
    #[pyfunction]
    fn lower_inputs(source: &str) -> PyResult<String> {
        input_sources::lower(decode(source)?)
            .map(|v| v.to_string())
            .map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn import_checks(source: &str) -> PyResult<String> {
        migration::import_checks(&decode(source)?)
            .map(|v| v.to_string())
            .map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn start(
        session: &str,
        procedure: &str,
        inputs: &str,
        actor: &str,
        listeners: &str,
        break_after_pay: bool,
    ) -> PyResult<String> {
        executor::start(
            session,
            procedure,
            inputs,
            actor,
            listeners,
            break_after_pay,
        )
        .map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn resume(session: &str, choice: &str, break_after_pay: bool) -> PyResult<String> {
        executor::resume(session, choice, break_after_pay).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn tick(session: &str) -> PyResult<String> {
        executor::tick(session).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn apply_command(session: &str, command: &str) -> PyResult<String> {
        executor::apply_command(session, command).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn evaluate(session: &str, procedure: &str, actor: &str) -> PyResult<String> {
        executor::evaluate(session, procedure, actor).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn replay_logged(session: &str, log: &str) -> PyResult<String> {
        executor::replay_logged(session, log).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn complete_command(body: &str, command: &str) -> PyResult<String> {
        executor::complete_command(body, command).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn resolve_kernel(request: &str) -> PyResult<String> {
        kernel::resolve(request).map_err(PyValueError::new_err)
    }
    /// The document a scenario's table plays when its rules are written as numbers.
    #[pyfunction]
    fn compile_kernels(book: &str, scenario: &str) -> PyResult<String> {
        let (book, scenario): (Value, Value) = (decode(book)?, decode(scenario)?);
        let mut document = crate::kernel_document::compile(&book).unwrap_or_default();
        crate::kernel_document::deal(&mut document, &book, &scenario);
        Ok(document.to_string())
    }
    #[pyfunction]
    fn resolve_check(request: &str) -> PyResult<String> {
        checks::evaluate(request).map_err(PyValueError::new_err)
    }
    /// The authored journeys with the World and Kit pages read in, the checks
    /// on them, or the document a table plays.
    #[pyfunction]
    fn author_journeys(step: &str, document: &str, world: &str, kit: &str) -> PyResult<String> {
        let read = |raw: &str| decode::<Value>(raw);
        let document = read(document)?;
        let out = match step {
            "gather" => crate::journeys::gather(&document, &read(world)?, &read(kit)?),
            "diagnose" => serde_json::to_value(crate::journeys::diagnose(&document))
                .map_err(|err| err.to_string()),
            "expand" => crate::journeys::expand(&document),
            // The opening screen of each seat when this document is tried out.
            "try" => {
                let table: Value = read(world)?;
                let people: Vec<crate::journeys::desk::Person> =
                    serde_json::from_value(table["people"].clone())
                        .map_err(|err| PyValueError::new_err(err.to_string()))?;
                let seed = table["seed"].as_str().unwrap_or("");
                crate::journeys::desk::Desk::new(&document, people, seed).and_then(|desk| {
                    desk.people()
                        .iter()
                        .filter(|person| person.kind == "pc")
                        .map(|person| Ok((person.id.clone(), desk.panel(&person.id)?)))
                        .collect::<Result<serde_json::Map<_, _>, String>>()
                        .map(Value::Object)
                })
            }
            other => Err(format!("unknown journeys step {other}")),
        };
        out.map(|value| value.to_string())
            .map_err(PyValueError::new_err)
    }
    /// The plan for a rule book's typed entries.
    #[pyfunction]
    fn plan_book(book: &str, owners: &str, revision: &str) -> PyResult<String> {
        let owners =
            serde_json::from_str(owners).map_err(|err| PyValueError::new_err(err.to_string()))?;
        Ok(crate::book_plan::compile(&decode(book)?, &owners, revision).to_string())
    }
    #[pyfunction]
    fn project_frame(request: &str) -> PyResult<String> {
        frame::project(request).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    #[pyo3(name = "gm_desk")]
    fn run_gm_desk(request: &str) -> PyResult<String> {
        super::gm_desk::gm_desk(request).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn decide_clock(request: &str) -> PyResult<String> {
        clocks::decide(request).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn split_outputs(request: &str) -> PyResult<String> {
        disclosure::split(request).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn seat_offers(view: &str) -> PyResult<String> {
        crate::offers::offers(view).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn compare_state(left: &str, right: &str) -> PyResult<String> {
        replay::compare_state(left, right).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn fingerprint(snapshot: &str) -> PyResult<String> {
        replay::fingerprint(snapshot).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn replay_step(step: &str) -> PyResult<String> {
        replay::replay_step(step).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn replay_close(body: &str) -> PyResult<String> {
        replay::replay_close(body).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn replay_traverse(steps: &str, close: &str) -> PyResult<String> {
        replay::traverse(steps, close).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn store_content_revision(document: &str) -> PyResult<String> {
        let document: Value = decode(document)?;
        store::Store::content_revision(&document).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn store_probe_sqlite(path: &str) -> PyResult<String> {
        let (integrity, schema_version) =
            host_store::probe_sqlite_file(path).map_err(PyValueError::new_err)?;
        Ok(json!({
            "integrity": integrity,
            "schema_version": schema_version,
        })
        .to_string())
    }
    #[pyfunction]
    fn store_upsert_scenario_version(
        path: &str,
        scenario_id: &str,
        document: &str,
        source: &str,
        revision: Option<&str>,
    ) -> PyResult<String> {
        let document: Value = decode(document)?;
        let mut store = store::Store::open(path).map_err(PyValueError::new_err)?;
        store
            .upsert_scenario_version(scenario_id, &document, source, revision)
            .map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn store_load_scenario_version(path: &str, revision: &str) -> PyResult<String> {
        let store = store::Store::open(path).map_err(PyValueError::new_err)?;
        let row = store
            .load_scenario_version(revision)
            .map_err(PyValueError::new_err)?;
        Ok(serde_json::to_string(&row).unwrap_or_else(|_| "null".into()))
    }
    #[pyfunction]
    fn store_load_action_log(path: &str, campaign_id: &str) -> PyResult<String> {
        let store = store::Store::open(path).map_err(PyValueError::new_err)?;
        let rows = store
            .load_action_log(campaign_id)
            .map_err(PyValueError::new_err)?;
        Ok(Value::Array(rows).to_string())
    }
    #[pyfunction]
    fn store_event_rows(path: &str, campaign_id: &str) -> PyResult<String> {
        let store = store::Store::open(path).map_err(PyValueError::new_err)?;
        let rows = store
            .event_rows(campaign_id)
            .map_err(PyValueError::new_err)?;
        Ok(Value::Array(rows).to_string())
    }
    #[pyfunction]
    fn store_seated_command(path: &str, campaign_id: &str, command_id: &str) -> PyResult<String> {
        let store = store::Store::open(path).map_err(PyValueError::new_err)?;
        let row = store
            .seated_command(campaign_id, command_id)
            .map_err(PyValueError::new_err)?;
        Ok(serde_json::to_string(&row).unwrap_or_else(|_| "null".into()))
    }
    #[pyfunction]
    fn store_remember_seated_command(
        path: &str,
        campaign_id: &str,
        command_id: &str,
        kind: &str,
        digest: &str,
        result: &str,
    ) -> PyResult<()> {
        let result: Value = decode(result)?;
        let mut store = store::Store::open(path).map_err(PyValueError::new_err)?;
        store
            .remember_seated_command(campaign_id, command_id, kind, digest, &result)
            .map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn store_commit_outcome(
        path: &str,
        campaign: &str,
        entities: &str,
        spec: &str,
        receipt: &str,
    ) -> PyResult<i64> {
        let campaign: Value = decode(campaign)?;
        let entities: Value = decode(entities)?;
        let spec: Value = decode(spec)?;
        let receipt: Value = decode(receipt)?;
        let record = store::CampaignRecord {
            id: campaign
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| PyValueError::new_err("campaign id missing"))?
                .to_string(),
            scenario_id: campaign
                .get("scenario_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            ruleset: campaign
                .get("ruleset")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            status: campaign
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("active")
                .to_string(),
            current_location: campaign
                .get("current_location")
                .and_then(Value::as_str)
                .map(str::to_string),
            procedure_state: campaign
                .get("procedure_state")
                .cloned()
                .unwrap_or_else(|| json!({})),
            roller_state: campaign.get("roller_state").cloned(),
            runtime: campaign.get("runtime").cloned(),
        };
        let entity_rows = entities
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|row| store::EntityRecord {
                id: row
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                kind: row
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                name: row
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                data: row.get("data").cloned().unwrap_or_else(|| json!({})),
            })
            .collect::<Vec<_>>();
        let mut store = store::Store::open(path).map_err(PyValueError::new_err)?;
        store
            .commit_outcome(&record, &entity_rows, &spec, &receipt)
            .map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn archive_commit_turn(
        path: &str,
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
        let pending = match pending {
            Some(raw) => Some(decode::<Value>(raw)?),
            None => None,
        };
        let rows = events.as_array().cloned().unwrap_or_default();
        let mut archive = archive::Archive::open(path).map_err(PyValueError::new_err)?;
        archive
            .commit_turn(
                campaign_id,
                &session_row,
                &command_row,
                &rows,
                pending.as_ref(),
                crash,
            )
            .map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn archive_session(path: &str, campaign_id: &str) -> PyResult<String> {
        let archive = archive::Archive::open(path).map_err(PyValueError::new_err)?;
        let row = archive
            .session(campaign_id)
            .map_err(PyValueError::new_err)?;
        Ok(serde_json::to_string(&row).unwrap_or_else(|_| "null".into()))
    }
    #[pyfunction]
    fn archive_command(path: &str, campaign_id: &str, command_id: &str) -> PyResult<String> {
        let archive = archive::Archive::open(path).map_err(PyValueError::new_err)?;
        let row = archive
            .command(campaign_id, command_id)
            .map_err(PyValueError::new_err)?;
        Ok(serde_json::to_string(&row).unwrap_or_else(|_| "null".into()))
    }
    #[pyfunction]
    fn archive_put_plan(path: &str, published: &str) -> PyResult<()> {
        let published: Value = decode(published)?;
        let mut archive = archive::Archive::open(path).map_err(PyValueError::new_err)?;
        archive.put_plan(&published).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn archive_plan_document(path: &str, digest: &str) -> PyResult<String> {
        let archive = archive::Archive::open(path).map_err(PyValueError::new_err)?;
        let row = archive
            .plan_document(digest)
            .map_err(PyValueError::new_err)?;
        Ok(serde_json::to_string(&row).unwrap_or_else(|_| "null".into()))
    }
    #[pyfunction]
    fn archive_stored_executor(path: &str, campaign_id: &str) -> PyResult<Option<String>> {
        let archive = archive::Archive::open(path).map_err(PyValueError::new_err)?;
        archive
            .stored_executor(campaign_id)
            .map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn archive_acknowledge(path: &str, event_id: &str, sink: &str) -> PyResult<String> {
        let mut archive = archive::Archive::open(path).map_err(PyValueError::new_err)?;
        archive
            .acknowledge(event_id, sink)
            .map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn archive_counts(path: &str) -> PyResult<String> {
        let archive = archive::Archive::open(path).map_err(PyValueError::new_err)?;
        archive
            .counts()
            .map(|value| value.to_string())
            .map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn campaign_evidence(campaign: &str, knower: &str) -> PyResult<Vec<String>> {
        let campaign: Value = decode(campaign)?;
        Ok(graph_mirror::evidence_of_campaign(&campaign, knower))
    }
    #[pyfunction]
    fn sheet_read(resources: &str, data: &str) -> PyResult<String> {
        sheet::read(&decode(resources)?, &decode(data)?)
            .map(|v| v.to_string())
            .map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn sheet_write(resources: &str, data: &str, values: &str) -> PyResult<String> {
        sheet::write(&decode(resources)?, &decode(data)?, &decode(values)?)
            .map(|v| v.to_string())
            .map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn sheet_seeds(resources: &str, data: &str) -> PyResult<String> {
        sheet::seed(&decode(resources)?, &decode(data)?)
            .map(|v| v.to_string())
            .map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn weighted_faces(supply: &str, tickets: Vec<i64>) -> PyResult<String> {
        executor::weighted_faces(&decode(supply)?, tickets)
            .map(|v| v.to_string())
            .map_err(PyValueError::new_err)
    }
    /// Read a character by a rulebook's own creation section: `check` a draft,
    /// lay out the `form`, or list the `faults` an author has to repair.
    #[pyfunction]
    fn creation_rules(command: &str, plan: &str, sheet: &str) -> PyResult<String> {
        let read = |text: &str| {
            serde_json::from_str::<serde_json::Value>(text)
                .map_err(|err| PyValueError::new_err(err.to_string()))
        };
        let (plan, sheet) = (read(plan)?, read(sheet)?);
        let answer = match command {
            "check" => crate::creation_plan::check(&plan, &sheet),
            "form" => crate::creation_plan::form(&plan, &sheet),
            "faults" => crate::creation_plan::faults(&plan)
                .into_iter()
                .map(|row| serde_json::json!({"path": row.path, "message": row.message}))
                .collect(),
            _ => return Err(PyValueError::new_err("unknown creation command")),
        };
        Ok(answer.to_string())
    }

    #[pyfunction]
    fn wave3_document(name: &str) -> PyResult<String> {
        wave3::document(name)
            .map(|v| v.to_string())
            .map_err(PyValueError::new_err)
    }
    #[pyfunction(name = "session_host")]
    fn host_session(request: &str) -> PyResult<String> {
        crate::session_host::session_host(request).map_err(PyValueError::new_err)
    }
    #[pyfunction(name = "platform_service")]
    fn host_platform(request: &str) -> PyResult<String> {
        crate::platform::platform_service(request).map_err(PyValueError::new_err)
    }
    #[pyfunction]
    fn parse_provider_actions(text: &str) -> String {
        crate::provider::parse_report(text)
    }
    #[pyfunction]
    fn clean_gm_text(text: &str) -> String {
        crate::provider::clean_gm_text(text)
    }
    #[pyfunction]
    fn gate_provider_actions(actions: &str) -> String {
        crate::provider::gate_report(actions)
    }
    #[pyfunction]
    fn assemble_gm_messages(request: &str) -> String {
        crate::provider::assemble_report(request)
    }
    #[pyfunction]
    fn ground_speech(request: &str) -> String {
        crate::provider::ground_report(request)
    }
    #[pyfunction]
    fn player_intents(request: &str) -> String {
        crate::provider::intent_report(request)
    }
    #[pyfunction]
    fn provider_cancel() {
        crate::provider::request_cancel();
    }
    #[pyfunction]
    fn provider_clear_cancel() {
        crate::provider::clear_cancel();
    }
    #[pyfunction]
    fn provider_cancelled() -> bool {
        crate::provider::is_cancelled()
    }
    #[pyfunction]
    fn provider_http_chat(py: Python<'_>, request: &str) -> String {
        let request = request.to_owned();
        py.detach(move || {
            let value: Value = serde_json::from_str(&request).unwrap_or(json!({}));
            crate::provider::http_chat(&value).to_string()
        })
    }
    #[pyfunction]
    fn provider_build(py: Python<'_>, request: &str) -> String {
        let request = request.to_owned();
        py.detach(move || {
            let value: Value = serde_json::from_str(&request).unwrap_or(json!({}));
            crate::provider::build_provider(&value).to_string()
        })
    }
    #[pyfunction]
    fn media_call(request: &str) -> String {
        crate::media::media_report(request)
    }
    #[pyfunction]
    fn voice_call(py: Python<'_>, request: &str) -> String {
        let request = request.to_owned();
        py.detach(move || crate::voice::voice_report(&request))
    }
    #[pyfunction]
    fn assist_call(request: &str) -> String {
        crate::assist::assist_report(request)
    }
    #[pyfunction(name = "table_host")]
    fn host_table(request: &str) -> PyResult<String> {
        crate::table_host::table_host(request).map_err(PyValueError::new_err)
    }
    #[pyfunction(name = "verify_object_url_for")]
    fn host_verify_object(secret: &[u8], url: &str, now: i64, method: &str) -> PyResult<String> {
        crate::platform::verify_object_url_for(secret, url, now, method)
            .map_err(PyValueError::new_err)
    }
    #[pyfunction(name = "verify_session")]
    fn host_verify_session(
        token: &str,
        now: i64,
        issuer: &str,
        secret: &[u8],
        jwks_json: Option<&str>,
    ) -> PyResult<String> {
        let jwks = match jwks_json {
            Some(raw) if !raw.is_empty() => Some(
                serde_json::from_str(raw).map_err(|err| PyValueError::new_err(err.to_string()))?,
            ),
            _ => None,
        };
        let claims = crate::platform::verify_session(token, now, issuer, secret, jwks.as_ref())
            .map_err(PyValueError::new_err)?;
        Ok(json!({"sub": claims.sub, "exp": claims.exp, "iss": claims.iss}).to_string())
    }
    #[pyfunction(name = "seller_profile")]
    fn host_seller_profile(database_url: &str, uid: &str) -> PyResult<String> {
        let mut client =
            crate::platform::neon::connect(database_url).map_err(PyValueError::new_err)?;
        match crate::platform::neon::seller_profile(&mut client, uid) {
            Ok(Some(profile)) => Ok(profile.to_string()),
            Ok(None) => Ok("null".into()),
            Err(err) => Err(PyValueError::new_err(err)),
        }
    }
    /// Refuse a save that only the Python rules could go on with.
    #[pyfunction]
    fn refuse_old_save(scenario: &str, database: &str, campaign: &str) -> PyResult<()> {
        crate::catalogue_play::live::refuse_old(std::path::Path::new(scenario), database, campaign)
            .map_err(PyValueError::new_err)
    }
    #[pymodule]
    fn enedi_core(m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add("AUTHORING_FORMAT", AUTHORING_FORMAT)?;
        m.add_function(wrap_pyfunction!(sheet_read, m)?)?;
        m.add_function(wrap_pyfunction!(sheet_write, m)?)?;
        m.add_function(wrap_pyfunction!(unplayable, m)?)?;
        m.add_function(wrap_pyfunction!(sheet_seeds, m)?)?;
        m.add_function(wrap_pyfunction!(weighted_faces, m)?)?;
        m.add_function(wrap_pyfunction!(wave3_document, m)?)?;
        m.add_function(wrap_pyfunction!(creation_rules, m)?)?;
        m.add_function(wrap_pyfunction!(rehearse_authoring, m)?)?;
        m.add_function(wrap_pyfunction!(compile_bundle, m)?)?;
        m.add_function(wrap_pyfunction!(host_plan, m)?)?;
        m.add_function(wrap_pyfunction!(margin, m)?)?;
        m.add_function(wrap_pyfunction!(succeeds, m)?)?;
        m.add_function(wrap_pyfunction!(can_afford, m)?)?;
        m.add_function(wrap_pyfunction!(checked_add, m)?)?;
        m.add_function(wrap_pyfunction!(input_faults, m)?)?;
        m.add_function(wrap_pyfunction!(lower_inputs, m)?)?;
        m.add_function(wrap_pyfunction!(import_checks, m)?)?;
        m.add_function(wrap_pyfunction!(compile_authoring, m)?)?;
        m.add_function(wrap_pyfunction!(authoring_schema, m)?)?;
        m.add_function(wrap_pyfunction!(import_content, m)?)?;
        m.add_function(wrap_pyfunction!(import_saved, m)?)?;
        m.add_function(wrap_pyfunction!(export_saved, m)?)?;
        m.add_function(wrap_pyfunction!(import_scenario, m)?)?;
        m.add_function(wrap_pyfunction!(import_scenario_file, m)?)?;
        m.add_function(wrap_pyfunction!(export_scenario, m)?)?;
        m.add_function(wrap_pyfunction!(knowledge_project, m)?)?;
        m.add_function(wrap_pyfunction!(play_catalogue, m)?)?;
        m.add_function(wrap_pyfunction!(stats_query, m)?)?;
        m.add_function(wrap_pyfunction!(extract_pdf_text, m)?)?;
        m.add_function(wrap_pyfunction!(classify_pack_path, m)?)?;
        m.add_function(wrap_pyfunction!(create_scenario_file, m)?)?;
        m.add_function(wrap_pyfunction!(scan_pack, m)?)?;
        m.add_function(wrap_pyfunction!(save_pack_queue, m)?)?;
        m.add_function(wrap_pyfunction!(commit_pack, m)?)?;
        m.add_function(wrap_pyfunction!(scenario_shelf, m)?)?;
        m.add_function(wrap_pyfunction!(rules_shelf, m)?)?;
        m.add_function(wrap_pyfunction!(rules_save, m)?)?;
        m.add_function(wrap_pyfunction!(rules_remove, m)?)?;
        m.add_function(wrap_pyfunction!(asset_index, m)?)?;
        m.add_function(wrap_pyfunction!(asset_part, m)?)?;
        m.add_function(wrap_pyfunction!(asset_save, m)?)?;
        m.add_function(wrap_pyfunction!(asset_copy, m)?)?;
        m.add_function(wrap_pyfunction!(asset_remove, m)?)?;
        m.add_function(wrap_pyfunction!(scenario_remove, m)?)?;
        m.add_function(wrap_pyfunction!(scenario_open, m)?)?;
        m.add_function(wrap_pyfunction!(scenario_save, m)?)?;
        m.add_function(wrap_pyfunction!(scenario_copy, m)?)?;
        m.add_function(wrap_pyfunction!(scenario_import, m)?)?;
        m.add_function(wrap_pyfunction!(round_trip, m)?)?;
        m.add_function(wrap_pyfunction!(start, m)?)?;
        m.add_function(wrap_pyfunction!(resume, m)?)?;
        m.add_function(wrap_pyfunction!(tick, m)?)?;
        m.add_function(wrap_pyfunction!(apply_command, m)?)?;
        m.add_function(wrap_pyfunction!(evaluate, m)?)?;
        m.add_function(wrap_pyfunction!(replay_logged, m)?)?;
        m.add_function(wrap_pyfunction!(complete_command, m)?)?;
        m.add_function(wrap_pyfunction!(resolve_kernel, m)?)?;
        m.add_function(wrap_pyfunction!(compile_kernels, m)?)?;
        m.add_function(wrap_pyfunction!(resolve_check, m)?)?;
        m.add_function(wrap_pyfunction!(project_frame, m)?)?;
        m.add_function(wrap_pyfunction!(split_outputs, m)?)?;
        m.add_function(wrap_pyfunction!(run_gm_desk, m)?)?;
        m.add_function(wrap_pyfunction!(decide_clock, m)?)?;
        m.add_function(wrap_pyfunction!(seat_offers, m)?)?;
        m.add_function(wrap_pyfunction!(author_journeys, m)?)?;
        m.add_function(wrap_pyfunction!(plan_book, m)?)?;
        m.add_function(wrap_pyfunction!(compare_state, m)?)?;
        m.add_function(wrap_pyfunction!(fingerprint, m)?)?;
        m.add_function(wrap_pyfunction!(replay_step, m)?)?;
        m.add_function(wrap_pyfunction!(replay_close, m)?)?;
        m.add_function(wrap_pyfunction!(replay_traverse, m)?)?;
        m.add_function(wrap_pyfunction!(store_content_revision, m)?)?;
        m.add_function(wrap_pyfunction!(store_probe_sqlite, m)?)?;
        m.add_function(wrap_pyfunction!(store_upsert_scenario_version, m)?)?;
        m.add_function(wrap_pyfunction!(store_load_scenario_version, m)?)?;
        m.add_function(wrap_pyfunction!(store_load_action_log, m)?)?;
        m.add_function(wrap_pyfunction!(store_event_rows, m)?)?;
        m.add_function(wrap_pyfunction!(store_seated_command, m)?)?;
        m.add_function(wrap_pyfunction!(store_remember_seated_command, m)?)?;
        m.add_function(wrap_pyfunction!(store_commit_outcome, m)?)?;
        m.add_function(wrap_pyfunction!(archive_commit_turn, m)?)?;
        m.add_function(wrap_pyfunction!(archive_session, m)?)?;
        m.add_function(wrap_pyfunction!(archive_command, m)?)?;
        m.add_function(wrap_pyfunction!(archive_put_plan, m)?)?;
        m.add_function(wrap_pyfunction!(archive_plan_document, m)?)?;
        m.add_function(wrap_pyfunction!(archive_stored_executor, m)?)?;
        m.add_function(wrap_pyfunction!(archive_acknowledge, m)?)?;
        m.add_function(wrap_pyfunction!(archive_counts, m)?)?;
        m.add_function(wrap_pyfunction!(campaign_evidence, m)?)?;
        m.add_class::<crate::python_persist::NativeStore>()?;
        m.add_class::<crate::python_persist::NativeArchive>()?;
        m.add_class::<crate::python_persist::NativeGraphMirror>()?;
        m.add_function(wrap_pyfunction!(host_session, m)?)?;
        m.add_function(wrap_pyfunction!(host_platform, m)?)?;
        m.add_function(wrap_pyfunction!(parse_provider_actions, m)?)?;
        m.add_function(wrap_pyfunction!(clean_gm_text, m)?)?;
        m.add_function(wrap_pyfunction!(gate_provider_actions, m)?)?;
        m.add_function(wrap_pyfunction!(assemble_gm_messages, m)?)?;
        m.add_function(wrap_pyfunction!(ground_speech, m)?)?;
        m.add_function(wrap_pyfunction!(player_intents, m)?)?;
        m.add_function(wrap_pyfunction!(provider_cancel, m)?)?;
        m.add_function(wrap_pyfunction!(provider_clear_cancel, m)?)?;
        m.add_function(wrap_pyfunction!(provider_cancelled, m)?)?;
        m.add_function(wrap_pyfunction!(provider_http_chat, m)?)?;
        m.add_function(wrap_pyfunction!(provider_build, m)?)?;
        m.add_function(wrap_pyfunction!(media_call, m)?)?;
        m.add_function(wrap_pyfunction!(voice_call, m)?)?;
        m.add_function(wrap_pyfunction!(assist_call, m)?)?;
        m.add_function(wrap_pyfunction!(host_table, m)?)?;
        m.add_function(wrap_pyfunction!(host_verify_object, m)?)?;
        m.add_function(wrap_pyfunction!(host_verify_session, m)?)?;
        m.add_function(wrap_pyfunction!(host_seller_profile, m)?)?;
        m.add_function(wrap_pyfunction!(refuse_old_save, m)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn minimal(format: Option<&str>) -> String {
        let mut doc = json!({
            "rules": {
                "owners": [], "fields": [], "facts": [], "tracks": [], "resources": [],
                "dice": [], "zones": [], "decks": [], "object_types": [], "templates": [],
                "places": [], "connections": [], "climates": [], "conditions": [],
                "clocks": [], "tables": [], "values": [], "procedures": [], "actions": [],
                "seats": [], "book_entries": [], "book_links": []
            },
            "presentation": {"title": "", "labels": {}, "advice": [], "panels": []}
        });
        if let Some(format) = format {
            doc["format"] = json!(format);
        }
        doc.to_string()
    }

    fn compiled(source: &str) -> Value {
        serde_json::from_str(&compile_json(source).unwrap()).unwrap()
    }

    #[test]
    fn format_constant_is_the_only_schema_value() {
        assert_eq!(
            serde_json::to_value(model::Version::AuthoringV2).unwrap(),
            json!(AUTHORING_FORMAT)
        );
        assert_eq!(
            schema()["$defs"]["Version"]["enum"],
            json!([AUTHORING_FORMAT])
        );
    }

    #[test]
    fn unknown_or_missing_format_is_a_diagnostic() {
        let ok = compiled(&minimal(Some(AUTHORING_FORMAT)));
        assert_eq!(ok["diagnostics"], json!([]));
        assert_eq!(ok["plan"]["format"], json!(AUTHORING_FORMAT));

        let missing = compiled(&minimal(None));
        let unknown = compiled(&minimal(Some("authoring_v1")));
        for report in [&missing, &unknown] {
            assert_eq!(report["plan"], Value::Null);
            assert_eq!(report["diagnostics"].as_array().unwrap().len(), 1);
            assert_eq!(report["diagnostics"][0]["path"], "/format");
            assert_eq!(report["diagnostics"][0]["code"], "UNKNOWN_FORMAT");
        }
        assert_eq!(
            missing["diagnostics"][0]["message"],
            "missing format; expected authoring_v2"
        );
        assert_eq!(
            unknown["diagnostics"][0]["message"],
            "unknown format \"authoring_v1\"; expected authoring_v2"
        );
    }
}
