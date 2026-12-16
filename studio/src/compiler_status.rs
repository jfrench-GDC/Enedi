//! Counts, offered actions, and field errors from the in-process compiler.
//!
//! A blank ruleset is imported and compiled with `enedi_core`. A family ruleset
//! is compiled by the Python profile compiler, which this process cannot call.
//! Those pages say so. They do not invent a second compiler.

use enedi_core::{compile, migration, model::Ruleset};
use rune::{El, col};
use rune_kit::Kit;
use serde_json::{Value, json};

use crate::model::Studio;
use crate::shell;

pub const UNAVAILABLE: &str = "This ruleset is compiled by the Python profile compiler. Studio cannot call that compiler from here, so these counts, Runs badges, and offered actions are not taken from a second compiler.";

pub enum CompilerView {
    /// `import_checks` produced a ruleset and `compile` accepted it.
    Ready {
        procedures: usize,
        values: usize,
        actions: Vec<(String, String)>,
    },
    /// The in-process compiler or its importer refused the document.
    Faults(Vec<Fault>),
    /// Only the Python profile compiler knows this ruleset.
    Unavailable,
}

pub struct Fault {
    pub code: String,
    pub message: String,
}

/// What the open ruleset can tell the in-process compiler.
pub fn view(s: &Studio) -> CompilerView {
    let Some(book) = s.open_book_doc() else {
        return CompilerView::Unavailable;
    };
    if book.family != "blank" || book.built_in || book.kernels.is_some() {
        return CompilerView::Unavailable;
    }
    let document = s.mechanic("procedures").unwrap_or_else(|| json!({}));
    let rows = document.get("procedures").and_then(Value::as_array);
    if rows.is_none_or(|rows| rows.is_empty()) {
        return CompilerView::Ready {
            procedures: 0,
            values: 0,
            actions: Vec::new(),
        };
    }
    let source = json!({
        "family": "blank",
        "sheet": "written",
        "name": book.name,
        "procedures": document,
    });
    match migration::import_checks(&source) {
        Ok(imported) => ready(&imported),
        Err(message) => CompilerView::Faults(faults_from(&message)),
    }
}

/// Actions the compiler published. `None` when it did not produce a plan.
pub fn offered(s: &Studio) -> Option<Vec<(String, String)>> {
    match view(s) {
        CompilerView::Ready { actions, .. } => Some(actions),
        _ => None,
    }
}

/// The unavailable line or the compiler's field errors. Empty when a plan is ready.
pub fn notice(s: &Studio, k: &Kit, page: &str) -> El {
    match view(s) {
        CompilerView::Unavailable => shell::prose(k, UNAVAILABLE).key(format!("{page}-compiler-unavailable")),
        CompilerView::Faults(faults) => fault_column(k, page, &faults),
        CompilerView::Ready { procedures, actions, .. } => shell::prose(
            k,
            &format!("{procedures} procedures and {} offered actions come from the compiler.", actions.len()),
        )
        .key(format!("{page}-compiler-ready")),
    }
}

/// Field errors for a page that only speaks when the compiler refused something.
pub fn faults(s: &Studio, k: &Kit, page: &str) -> El {
    match view(s) {
        CompilerView::Faults(faults) => fault_column(k, page, &faults),
        _ => col(),
    }
}

fn fault_column(k: &Kit, page: &str, faults: &[Fault]) -> El {
    let mut column = col().w_full().min_w(0.0).gap(6.0).key(format!("{page}-compiler"));
    for fault in faults {
        let key = format!("{page}-compiler-{}", fault.code);
        column = column.child(shell::prose(k, &fault.message).key(key));
    }
    column
}

fn ready(imported: &Value) -> CompilerView {
    let Ok(ruleset) = serde_json::from_value::<Ruleset>(imported["draft"].clone()) else {
        return CompilerView::Faults(vec![Fault {
            code: "error".into(),
            message: "The imported draft could not be read.".into(),
        }]);
    };
    let report = compile(&ruleset);
    if !report.diagnostics.is_empty() {
        return CompilerView::Faults(
            report
                .diagnostics
                .iter()
                .map(|row| Fault {
                    code: row.code.into(),
                    message: format!("{} {}: {}", row.path, row.code, row.message),
                })
                .collect(),
        );
    }
    let procedures = report.index.values().filter(|path| path.contains("/procedures/")).count();
    let values = report.index.values().filter(|path| path.contains("/values/")).count();
    let mut actions = Vec::new();
    for keys in report.actions.values() {
        for key in keys {
            let id = key.rsplit('.').next().unwrap_or(key);
            let label = ruleset
                .presentation
                .labels
                .get(&format!("actor.procedure.{id}"))
                .cloned()
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| id.to_string());
            actions.push((id.to_string(), label));
        }
    }
    CompilerView::Ready { procedures, values, actions }
}

fn faults_from(message: &str) -> Vec<Fault> {
    if let Ok(Value::Array(rows)) = serde_json::from_str::<Value>(message) {
        let faults: Vec<Fault> = rows
            .iter()
            .filter_map(|row| {
                let code = row.get("code").and_then(Value::as_str)?.to_string();
                let path = row.get("path").and_then(Value::as_str).unwrap_or("");
                let text = row.get("message").and_then(Value::as_str).unwrap_or(message);
                Some(Fault {
                    code,
                    message: format!("{path} {text}"),
                })
            })
            .collect();
        if !faults.is_empty() {
            return faults;
        }
    }
    vec![Fault {
        code: "error".into(),
        message: message.to_string(),
    }]
}
