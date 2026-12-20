//! In-process authoring compiler. Rehearsal walks an authoring case and the
//! executor walks a campaign procedure. A check's margin is [`resolution`].
mod catalogues;
pub mod checks;
mod compiler;
pub mod document;
pub mod executor;
pub mod kernel;
pub mod migration;
pub mod model;
pub mod offers;
pub mod rehearsal;
pub mod replay;
pub mod resolution;
pub mod sheet;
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
