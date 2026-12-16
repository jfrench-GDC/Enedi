//! In-process authoring compiler. Typed rehearsal stays separate from live execution.
mod catalogues;
mod compiler;
pub mod executor;
pub mod migration;
pub mod model;
pub mod offers;
pub mod rehearsal;
pub mod replay;
pub use compiler::{compile, Report};
use model::Ruleset;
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

pub fn compile_json(source: &str) -> Result<String, serde_json::Error> {
    let doc: Ruleset = serde_json::from_str(source)?;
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
    fn complete_command(body: &str, command: &str) -> PyResult<String> {
        executor::complete_command(body, command).map_err(PyValueError::new_err)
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
    #[pymodule]
    fn enedi_core(m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add_function(wrap_pyfunction!(rehearse_authoring, m)?)?;
        m.add_function(wrap_pyfunction!(import_checks, m)?)?;
        m.add_function(wrap_pyfunction!(compile_authoring, m)?)?;
        m.add_function(wrap_pyfunction!(authoring_schema, m)?)?;
        m.add_function(wrap_pyfunction!(round_trip, m)?)?;
        m.add_function(wrap_pyfunction!(start, m)?)?;
        m.add_function(wrap_pyfunction!(resume, m)?)?;
        m.add_function(wrap_pyfunction!(tick, m)?)?;
        m.add_function(wrap_pyfunction!(apply_command, m)?)?;
        m.add_function(wrap_pyfunction!(complete_command, m)?)?;
        m.add_function(wrap_pyfunction!(seat_offers, m)?)?;
        m.add_function(wrap_pyfunction!(compare_state, m)?)?;
        m.add_function(wrap_pyfunction!(fingerprint, m)?)?;
        m.add_function(wrap_pyfunction!(replay_step, m)?)?;
        m.add_function(wrap_pyfunction!(replay_close, m)?)?;
        Ok(())
    }
}
