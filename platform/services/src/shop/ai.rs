//! Injectable AI reviewer. Live gateways stay in the Node adapter.
//! Tests use `FixedAiReviewer` so shop checks do not need a network model.

use super::checks::{parse_ai_reply, AiNotes, Credits, Declarations, Fingerprint};
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct AiReviewInput<'a> {
    pub kind: &'a str,
    pub title: &'a str,
    pub summary: &'a str,
    pub credits: &'a Credits,
    pub declarations: &'a Declarations,
    pub fingerprint: &'a Fingerprint,
}

pub trait AiReviewer {
    fn review(&self, input: &AiReviewInput<'_>) -> AiNotes;
}

/// Production stand-in when the adapter has not supplied notes.
#[derive(Debug, Default, Clone, Copy)]
pub struct UnavailableAiReviewer;

impl AiReviewer for UnavailableAiReviewer {
    fn review(&self, _input: &AiReviewInput<'_>) -> AiNotes {
        AiNotes {
            error: Some("No AI reviewer is configured.".into()),
            ..Default::default()
        }
    }
}

/// Test provider that returns a canned review.
#[derive(Debug, Clone)]
pub struct FixedAiReviewer {
    pub notes: AiNotes,
}

impl AiReviewer for FixedAiReviewer {
    fn review(&self, _input: &AiReviewInput<'_>) -> AiNotes {
        self.notes.clone()
    }
}

/// Adapter-supplied notes or a raw model reply. Parse failures become unavailable.
#[derive(Debug, Clone)]
pub struct SuppliedAiReviewer {
    pub notes: AiNotes,
}

impl SuppliedAiReviewer {
    pub fn from_adapter_value(value: &Value) -> Self {
        if value.is_null() {
            return Self {
                notes: UnavailableAiReviewer.review(&AiReviewInput {
                    kind: "",
                    title: "",
                    summary: "",
                    credits: &Credits {
                        designer: String::new(),
                        author: String::new(),
                        publisher: String::new(),
                        developer: String::new(),
                    },
                    declarations: &Declarations {
                        owns_rights: true,
                        ai_use: "none".into(),
                        ai_details: String::new(),
                        sources: String::new(),
                        credits_sources: true,
                        accepts_terms: true,
                    },
                    fingerprint: &Fingerprint {
                        files: Vec::new(),
                        images: Vec::new(),
                        minhash: None,
                        words: 0,
                        preview: String::new(),
                    },
                }),
            };
        }
        if let Some(error) = value.get("error").and_then(Value::as_str) {
            return Self {
                notes: AiNotes {
                    error: Some(error.to_string()),
                    ..Default::default()
                },
            };
        }
        if value.get("originality").is_some() || value.get("ai_generated").is_some() {
            let notes = serde_json::from_value(value.clone()).unwrap_or(AiNotes {
                error: Some("AI review notes unavailable; review by hand.".into()),
                ..Default::default()
            });
            return Self { notes };
        }
        let content = value
            .get("content")
            .cloned()
            .unwrap_or_else(|| value.clone());
        match parse_ai_reply(&content) {
            Ok(notes) => Self { notes },
            Err(err) => Self {
                notes: AiNotes {
                    error: Some(err.to_string()),
                    ..Default::default()
                },
            },
        }
    }
}

impl AiReviewer for SuppliedAiReviewer {
    fn review(&self, _input: &AiReviewInput<'_>) -> AiNotes {
        self.notes.clone()
    }
}
