//! In-process authoring compiler. Rehearsal walks an authoring case and the
//! executor walks a campaign procedure. A check's margin is [`resolution`].
#[cfg(not(target_arch = "wasm32"))]
pub mod archive;
#[cfg(not(target_arch = "wasm32"))]
pub mod audio;
#[cfg(not(target_arch = "wasm32"))]
pub mod board;
#[cfg(not(target_arch = "wasm32"))]
pub mod book_plan;
#[cfg(not(target_arch = "wasm32"))]
pub mod catalog_profile;
mod catalogues;
pub mod checks;
pub mod commands;
mod compiler;
pub mod content;
#[cfg(not(target_arch = "wasm32"))]
pub mod context_play;
pub mod creation;
pub mod document;
pub mod executor;
#[cfg(not(target_arch = "wasm32"))]
pub mod gm;
#[cfg(not(target_arch = "wasm32"))]
pub mod graph_mirror;
#[cfg(not(target_arch = "wasm32"))]
pub mod host_store;
pub mod kernel;
pub mod kernel_check;
#[cfg(not(target_arch = "wasm32"))]
pub mod light;
pub mod migration;
#[cfg(not(target_arch = "wasm32"))]
pub mod mirror;
pub mod model;
pub mod offers;
pub mod pack;
#[cfg(not(target_arch = "wasm32"))]
pub mod pdf;
#[cfg(not(target_arch = "wasm32"))]
pub mod portraits;
#[cfg(not(target_arch = "wasm32"))]
pub mod procedure_check;
#[cfg(not(target_arch = "wasm32"))]
pub mod procedure_sets;
pub mod protocol_preview;
pub mod provider;
#[cfg(feature = "python")]
mod python_persist;
pub mod rehearsal;
pub mod replay;
pub mod resolution;
#[cfg(not(target_arch = "wasm32"))]
pub mod scenario_check;
pub mod session_host;
pub mod sheet;
#[cfg(not(target_arch = "wasm32"))]
pub mod stats;
#[cfg(not(target_arch = "wasm32"))]
pub mod stats_batch;
#[cfg(not(target_arch = "wasm32"))]
pub mod stats_replay;
#[cfg(not(target_arch = "wasm32"))]
pub mod stats_seated;
#[cfg(not(target_arch = "wasm32"))]
pub mod store;
#[cfg(not(target_arch = "wasm32"))]
pub mod table_host;
pub mod try_it;
#[cfg(not(target_arch = "wasm32"))]
pub mod voice;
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
    use pyo3::{exceptions::PyValueError, prelude::*};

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
    fn export_scenario(document: &str, encoding: &str) -> String {
        content::export_scenario(document, encoding)
    }
    #[pyfunction]
    fn classify_pack_path(rel: &str) -> String {
        pack::classify_path(rel)
    }
    #[pyfunction]
    fn build_pack_queue(request: &str) -> String {
        pack::build_queue_from_listing(request)
    }
    #[pyfunction]
    fn convert_pack(request: &str) -> String {
        pack::convert_pack(request)
    }
    #[pyfunction]
    fn commit_pack_authored(request: &str) -> String {
        pack::commit_authored(request)
    }
    #[pyfunction]
    fn create_pack_scenario_file(request: &str) -> String {
        pack::create_scenario_file(request)
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn extract_pdf(path: &str) -> String {
        pdf::extract_pdf(path)
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn parse_pdf_text(text: &str) -> String {
        pdf::parse_pdf_text(text)
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn kit_from_pdf_text(text: &str) -> String {
        pdf::kit_from_pdf_text(text)
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn harvest_pdf_text(text: &str) -> String {
        pdf::harvest_pdf_text(text)
    }
    #[pyfunction]
    fn parse_provider_actions(text: &str) -> String {
        provider::parse_actions(text)
    }
    #[pyfunction]
    fn clean_provider_text(text: &str) -> String {
        provider::clean_gm_text(text)
    }
    #[pyfunction]
    fn provider_chat(request: &str) -> String {
        provider::chat(request)
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn voice_transcribe(
        audio: Vec<u8>,
        content_type: &str,
        model_dir: Option<String>,
        fetch: Option<bool>,
    ) -> String {
        let directory = model_dir
            .as_deref()
            .filter(|text| !text.is_empty())
            .map(std::path::Path::new);
        let fetch = fetch.unwrap_or_else(|| std::env::var_os("DM_PARAKEET_DIR").is_none());
        serde_json::to_string(&voice::transcribe_bytes(
            &audio,
            content_type,
            directory,
            fetch,
            None,
        ))
        .unwrap_or_else(|_| {
            "{\"ok\":false,\"error\":\"Parakeet could not transcribe that\"}".into()
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn voice_status(model_dir: Option<String>, fetch: Option<bool>) -> String {
        let directory = model_dir
            .as_deref()
            .filter(|text| !text.is_empty())
            .map(std::path::Path::new);
        let fetch = fetch.unwrap_or_else(|| std::env::var_os("DM_PARAKEET_DIR").is_none());
        serde_json::to_string(&voice::status(directory, fetch)).unwrap_or_else(|_| "{}".into())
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
    #[pyfunction]
    fn resolve_check(request: &str) -> PyResult<String> {
        checks::evaluate(request).map_err(PyValueError::new_err)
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
    fn campaign_describe(campaign: &str, knower: &str) -> PyResult<Vec<String>> {
        let campaign: Value = decode(campaign)?;
        Ok(graph_mirror::describe_pack(&campaign, knower))
    }
    #[pyfunction]
    fn campaign_ground(
        campaign: &str,
        text: &str,
        listeners: Option<Vec<String>>,
    ) -> PyResult<String> {
        let campaign: Value = decode(campaign)?;
        Ok(graph_mirror::ground_text(
            &campaign,
            text,
            listeners.as_deref(),
        ))
    }
    #[pyfunction]
    fn campaign_npc_ceiling(campaign: &str, npc_id: &str) -> PyResult<Vec<String>> {
        let campaign: Value = decode(campaign)?;
        Ok(graph_mirror::npc_ceiling(&campaign, npc_id))
    }
    #[pyfunction]
    fn campaign_npc_surroundings(campaign: &str, npc_id: &str) -> PyResult<Vec<String>> {
        let campaign: Value = decode(campaign)?;
        Ok(graph_mirror::npc_surroundings(&campaign, npc_id, 5))
    }
    #[pyfunction]
    fn campaign_ground_npc(campaign: &str, text: &str, npc_id: &str) -> PyResult<String> {
        let campaign: Value = decode(campaign)?;
        Ok(graph_mirror::ground_npc_speech(&campaign, text, npc_id))
    }
    #[pyfunction]
    fn campaign_context_tail(campaign: &str) -> PyResult<Vec<String>> {
        let campaign: Value = decode(campaign)?;
        Ok(graph_mirror::context_tail(&campaign))
    }
    #[pyfunction]
    fn campaign_context_scene(campaign: &str, scenario: &str) -> PyResult<String> {
        let campaign: Value = decode(campaign)?;
        let scenario: Value = decode(scenario)?;
        Ok(graph_mirror::context_scene(&campaign, &scenario).to_string())
    }
    #[pyfunction]
    fn campaign_context_play(campaign: &str, book: &str) -> PyResult<String> {
        let campaign: Value = decode(campaign)?;
        let book: Value = decode(book)?;
        Ok(context_play::lines(&campaign, &book).to_string())
    }
    #[pyfunction]
    fn campaign_context_block(campaign: &str, scenario: &str, book: &str) -> PyResult<String> {
        let campaign: Value = decode(campaign)?;
        let scenario: Value = decode(scenario)?;
        let book: Value = decode(book)?;
        Ok(graph_mirror::context_block(&campaign, &scenario, &book))
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn gm_turn(request: &str) -> String {
        gm::turn(request)
    }
    #[pyfunction]
    fn campaign_protocol_pack(campaign: &str, knower: &str, last_n: usize) -> PyResult<String> {
        let campaign: Value = decode(campaign)?;
        Ok(graph_mirror::protocol_pack(&campaign, knower, last_n).to_string())
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn check_kernel(spec: &str) -> PyResult<String> {
        let spec: Value = decode(spec)?;
        kernel_check::validate(&spec)
            .map(|value| value.to_string())
            .map_err(pyo3::exceptions::PyValueError::new_err)
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn preview_kernel(request: &str) -> PyResult<String> {
        let request: Value = decode(request)?;
        kernel_check::preview(&request)
            .map(|value| value.to_string())
            .map_err(pyo3::exceptions::PyValueError::new_err)
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn preview_protocol(request: &str) -> PyResult<String> {
        let request: Value = decode(request)?;
        protocol_preview::preview(&request)
            .map(|value| value.to_string())
            .map_err(pyo3::exceptions::PyValueError::new_err)
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn light_reading(request: &str) -> PyResult<String> {
        let request: Value = decode(request)?;
        light::studio_reading(&request)
            .map(|value| value.to_string())
            .map_err(pyo3::exceptions::PyValueError::new_err)
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn board_apply(path: &str, request: &str, kit: &str) -> PyResult<String> {
        let request: Value = decode(request)?;
        let kit: Value = decode(kit)?;
        match board::apply_board(std::path::Path::new(path), &request, &kit) {
            Ok(result) => Ok(result.to_string()),
            Err(err) => Err(pyo3::exceptions::PyValueError::new_err(err)),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn audio_safe_name(name: &str) -> Option<String> {
        audio::safe_name(name)
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn audio_content_type(name: &str) -> String {
        audio::content_type(name).to_string()
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn audio_store_loop(scenario_path: &str, name: &str, data: &[u8]) -> PyResult<String> {
        audio::store_loop(scenario_path, name, data)
            .map(|value| value.to_string())
            .map_err(PyValueError::new_err)
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn audio_resolve_loop(scenario_path: &str, name: &str) -> Option<String> {
        audio::resolve_loop(scenario_path, name).map(|path| path.to_string_lossy().into_owned())
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[pyfunction]
    fn audio_list_loops(scenario_path: &str) -> String {
        serde_json::to_string(&audio::list_loops(scenario_path)).unwrap_or_else(|_| "[]".into())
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
    #[pyfunction(name = "session_host")]
    fn host_session(request: &str) -> PyResult<String> {
        crate::session_host::session_host(request).map_err(PyValueError::new_err)
    }
    #[pymodule]
    fn enedi_core(m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add("AUTHORING_FORMAT", AUTHORING_FORMAT)?;
        m.add_function(wrap_pyfunction!(sheet_seeds, m)?)?;
        m.add_function(wrap_pyfunction!(weighted_faces, m)?)?;
        m.add_function(wrap_pyfunction!(rehearse_authoring, m)?)?;
        m.add_function(wrap_pyfunction!(compile_bundle, m)?)?;
        m.add_function(wrap_pyfunction!(margin, m)?)?;
        m.add_function(wrap_pyfunction!(succeeds, m)?)?;
        m.add_function(wrap_pyfunction!(can_afford, m)?)?;
        m.add_function(wrap_pyfunction!(checked_add, m)?)?;
        m.add_function(wrap_pyfunction!(import_checks, m)?)?;
        m.add_function(wrap_pyfunction!(compile_authoring, m)?)?;
        m.add_function(wrap_pyfunction!(authoring_schema, m)?)?;
        m.add_function(wrap_pyfunction!(import_content, m)?)?;
        m.add_function(wrap_pyfunction!(import_saved, m)?)?;
        m.add_function(wrap_pyfunction!(export_saved, m)?)?;
        m.add_function(wrap_pyfunction!(import_scenario, m)?)?;
        m.add_function(wrap_pyfunction!(export_scenario, m)?)?;
        m.add_function(wrap_pyfunction!(classify_pack_path, m)?)?;
        m.add_function(wrap_pyfunction!(build_pack_queue, m)?)?;
        m.add_function(wrap_pyfunction!(convert_pack, m)?)?;
        m.add_function(wrap_pyfunction!(commit_pack_authored, m)?)?;
        m.add_function(wrap_pyfunction!(create_pack_scenario_file, m)?)?;
        m.add_function(wrap_pyfunction!(extract_pdf, m)?)?;
        m.add_function(wrap_pyfunction!(parse_pdf_text, m)?)?;
        m.add_function(wrap_pyfunction!(kit_from_pdf_text, m)?)?;
        m.add_function(wrap_pyfunction!(harvest_pdf_text, m)?)?;
        m.add_function(wrap_pyfunction!(parse_provider_actions, m)?)?;
        m.add_function(wrap_pyfunction!(clean_provider_text, m)?)?;
        m.add_function(wrap_pyfunction!(provider_chat, m)?)?;
        m.add_function(wrap_pyfunction!(round_trip, m)?)?;
        m.add_function(wrap_pyfunction!(start, m)?)?;
        m.add_function(wrap_pyfunction!(resume, m)?)?;
        m.add_function(wrap_pyfunction!(tick, m)?)?;
        m.add_function(wrap_pyfunction!(apply_command, m)?)?;
        m.add_function(wrap_pyfunction!(evaluate, m)?)?;
        m.add_function(wrap_pyfunction!(replay_logged, m)?)?;
        m.add_function(wrap_pyfunction!(complete_command, m)?)?;
        m.add_function(wrap_pyfunction!(resolve_kernel, m)?)?;
        m.add_function(wrap_pyfunction!(resolve_check, m)?)?;
        m.add_function(wrap_pyfunction!(seat_offers, m)?)?;
        m.add_function(wrap_pyfunction!(compare_state, m)?)?;
        m.add_function(wrap_pyfunction!(fingerprint, m)?)?;
        m.add_function(wrap_pyfunction!(replay_step, m)?)?;
        m.add_function(wrap_pyfunction!(replay_close, m)?)?;
        m.add_function(wrap_pyfunction!(replay_traverse, m)?)?;
        m.add_function(wrap_pyfunction!(store_content_revision, m)?)?;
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
        m.add_function(wrap_pyfunction!(campaign_describe, m)?)?;
        m.add_function(wrap_pyfunction!(campaign_ground, m)?)?;
        m.add_function(wrap_pyfunction!(campaign_npc_ceiling, m)?)?;
        m.add_function(wrap_pyfunction!(campaign_npc_surroundings, m)?)?;
        m.add_function(wrap_pyfunction!(campaign_ground_npc, m)?)?;
        m.add_function(wrap_pyfunction!(campaign_context_tail, m)?)?;
        m.add_function(wrap_pyfunction!(campaign_context_scene, m)?)?;
        m.add_function(wrap_pyfunction!(campaign_context_play, m)?)?;
        m.add_function(wrap_pyfunction!(campaign_context_block, m)?)?;
        m.add_function(wrap_pyfunction!(campaign_protocol_pack, m)?)?;
        #[cfg(not(target_arch = "wasm32"))]
        {
            m.add_function(wrap_pyfunction!(check_kernel, m)?)?;
            m.add_function(wrap_pyfunction!(preview_kernel, m)?)?;
            m.add_function(wrap_pyfunction!(preview_protocol, m)?)?;
            m.add_function(wrap_pyfunction!(light_reading, m)?)?;
            m.add_function(wrap_pyfunction!(board_apply, m)?)?;
            m.add_function(wrap_pyfunction!(audio_safe_name, m)?)?;
            m.add_function(wrap_pyfunction!(audio_content_type, m)?)?;
            m.add_function(wrap_pyfunction!(audio_store_loop, m)?)?;
            m.add_function(wrap_pyfunction!(audio_resolve_loop, m)?)?;
            m.add_function(wrap_pyfunction!(audio_list_loops, m)?)?;
            m.add_function(wrap_pyfunction!(voice_transcribe, m)?)?;
            m.add_function(wrap_pyfunction!(voice_status, m)?)?;
            m.add_function(wrap_pyfunction!(gm_turn, m)?)?;
        }
        m.add_class::<crate::python_persist::NativeStore>()?;
        m.add_class::<crate::python_persist::NativeArchive>()?;
        m.add_class::<crate::python_persist::NativeGraphMirror>()?;
        m.add_function(wrap_pyfunction!(host_session, m)?)?;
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
