use std::fs;
use std::path::Path;

use enedi_core::document::host_plan;
use enedi_core::AUTHORING_FORMAT;
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub path: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct Loaded {
    pub id: String,
    pub title: String,
    pub source: Value,
    pub plan: Value,
    pub compiled: bool,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn read_path(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|err| format!("could not read {}: {err}", path.display()))
}

pub fn parse_document(text: &str) -> Result<Value, String> {
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        return Ok(value);
    }
    serde_yaml::from_str(text).map_err(|err| format!("could not parse YAML or JSON: {err}"))
}

pub fn catalog_or_builtin(value: &Value) -> bool {
    if value.get("built_in").and_then(Value::as_bool) == Some(true) {
        return true;
    }
    value.get("format").is_none()
        && (value.get("starting_location").is_some()
            || value.get("npcs").is_some()
            || value.get("ruleset").is_some())
}

pub fn rust_import(text: &str) -> Result<Value, Vec<Diagnostic>> {
    let value = parse_document(text).map_err(|message| {
        vec![Diagnostic {
            path: "/".into(),
            code: "PARSE".into(),
            message,
        }]
    })?;
    if catalog_or_builtin(&value) {
        return Err(vec![Diagnostic {
            path: "/".into(),
            code: "COMPATIBILITY".into(),
            message: "catalog and builtin scenarios are not imported by this CLI".into(),
        }]);
    }
    load_authoring(&value).map(|loaded| {
        json!({
            "ok": true,
            "document": loaded.source,
            "id": loaded.id,
        })
    })
}

pub fn load_authoring(value: &Value) -> Result<Loaded, Vec<Diagnostic>> {
    if catalog_or_builtin(value) {
        return Err(vec![Diagnostic {
            path: "/".into(),
            code: "COMPATIBILITY".into(),
            message: "catalog and builtin scenarios stay on the compatibility path; this CLI plays rust-pinned procedure campaigns".into(),
        }]);
    }
    if let Some(plan) = compiled_plan(value) {
        return Ok(Loaded {
            id: plan_id(value, &plan),
            title: plan_title(value),
            source: value.clone(),
            plan,
            compiled: true,
            diagnostics: Vec::new(),
        });
    }
    match value.get("format").and_then(Value::as_str) {
        Some(AUTHORING_FORMAT) => {}
        None => {
            return Err(vec![Diagnostic {
                path: "/format".into(),
                code: "UNKNOWN_FORMAT".into(),
                message: format!("missing format; expected {AUTHORING_FORMAT}"),
            }]);
        }
        Some(found) => {
            return Err(vec![Diagnostic {
                path: "/format".into(),
                code: "UNKNOWN_FORMAT".into(),
                message: format!("unknown format {found:?}; expected {AUTHORING_FORMAT}"),
            }]);
        }
    }
    let report = host_plan(value);
    let diagnostics = diagnostics_of(&report);
    if report.get("ok") != Some(&Value::Bool(true)) {
        return Err(if diagnostics.is_empty() {
            vec![Diagnostic {
                path: "/".into(),
                code: "INVALID".into(),
                message: "the authoring document did not compile".into(),
            }]
        } else {
            diagnostics
        });
    }
    let plan = report.get("plan").cloned().unwrap_or(Value::Null);
    if !plan.is_object() {
        return Err(vec![Diagnostic {
            path: "/rules/procedures".into(),
            code: "INVALID".into(),
            message: "the compiled host plan is missing".into(),
        }]);
    }
    Ok(Loaded {
        id: value
            .pointer("/presentation/title")
            .and_then(Value::as_str)
            .filter(|title| !title.is_empty())
            .unwrap_or("campaign")
            .to_string(),
        title: value
            .pointer("/presentation/title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        source: value.clone(),
        plan,
        compiled: true,
        diagnostics: Vec::new(),
    })
}

pub fn validate_text(text: &str) -> Result<Loaded, Vec<Diagnostic>> {
    let value = parse_document(text).map_err(|message| {
        vec![Diagnostic {
            path: "/".into(),
            code: "PARSE".into(),
            message,
        }]
    })?;
    load_authoring(&value)
}

fn compiled_plan(value: &Value) -> Option<Value> {
    if value.get("format").is_some() {
        return None;
    }
    if value
        .get("procedures")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty())
        && value.get("version").is_some()
    {
        return Some(value.clone());
    }
    for key in ["plan", "host", "document"] {
        if let Some(plan) = value.get(key) {
            if plan
                .get("procedures")
                .and_then(Value::as_array)
                .is_some_and(|rows| !rows.is_empty())
            {
                return Some(plan.clone());
            }
        }
    }
    None
}

fn plan_id(value: &Value, plan: &Value) -> String {
    value
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| plan.get("revision").and_then(Value::as_str))
        .unwrap_or("campaign")
        .to_string()
}

fn plan_title(value: &Value) -> String {
    value
        .get("title")
        .and_then(Value::as_str)
        .or_else(|| value.pointer("/presentation/title").and_then(Value::as_str))
        .unwrap_or("")
        .to_string()
}

fn diagnostics_of(report: &Value) -> Vec<Diagnostic> {
    report
        .get("diagnostics")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| Diagnostic {
            path: row
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("/")
                .to_string(),
            code: row
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("INVALID")
                .to_string(),
            message: row
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("refused")
                .to_string(),
        })
        .collect()
}
