//! The one shape of a problem found in a rulebook or a scenario.
//!
//! Every checker answers with it: the authoring compiler, the procedure and
//! journey checks, character creation, the book plan, Try It, and the readers of
//! saved files. `code` is stable, so a page can look it up. `message` is for the
//! author and may be reworded.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;
use std::fmt;

/// The code of a problem that no page looks up by itself.
pub const INVALID: &str = "INVALID";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// The document cannot be played or published.
    #[default]
    Error,
    /// It can, and an author may want to look.
    Warning,
}

/// What an author can do about a problem.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Repair {
    Advice(String),
    Link(Box<Link>),
    #[default]
    None,
}

/// The field that names an entry which is gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub field: String,
    pub missing: String,
}

impl Repair {
    pub fn is_empty(&self) -> bool {
        match self {
            Repair::Advice(text) => text.is_empty(),
            Repair::Link(_) => false,
            Repair::None => true,
        }
    }
}

impl fmt::Display for Repair {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Repair::Advice(text) => out.write_str(text),
            Repair::Link(link) => write!(out, "Change {} from {}.", link.field, link.missing),
            Repair::None => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// The field to change: `/zones/0/owner` in a saved file, or
    /// `procedures.brace.steps.0.op` where an entry is found by its id. Empty
    /// when the whole document is at fault.
    #[serde(default)]
    pub path: String,
    #[serde(default = "invalid")]
    pub code: Cow<'static, str>,
    #[serde(default)]
    pub severity: Severity,
    pub message: String,
    #[serde(default, skip_serializing_if = "Repair::is_empty")]
    pub repair: Repair,
}

fn invalid() -> Cow<'static, str> {
    INVALID.into()
}

impl Diagnostic {
    pub fn error(
        path: impl Into<String>,
        code: impl Into<Cow<'static, str>>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            path: path.into(),
            code: code.into(),
            severity: Severity::Error,
            message: message.into(),
            repair: Repair::None,
        }
    }

    pub fn warning(
        path: impl Into<String>,
        code: impl Into<Cow<'static, str>>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity: Severity::Warning,
            ..Self::error(path, code, message)
        }
    }

    pub fn repaired_by(mut self, repair: Repair) -> Self {
        self.repair = repair;
        self
    }

    /// The rows of a report's `diagnostics`. A row with no message is left out.
    pub fn rows(rows: &Value) -> Vec<Self> {
        rows.as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| Self::deserialize(row).ok())
            .collect()
    }
}
