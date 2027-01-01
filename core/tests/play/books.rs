//! The words that the written books use, and the books that come in more than one shape.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

pub const CHECK_SKILL: &str = "Guns";
pub const CHECK_STAT: &str = "DEX";
pub const CHECK_ACTION: &str = "Prowl";
pub const CLUE_ABILITY: &str = "Evidence Collection";
pub const CLUE_FACT: &str = "blotter-page";
pub const CLUE_EXTRA_FACT: &str = "blotter-extra";
pub const POWER_FACT: &str = "declared-working";
pub const COMPARE_RANK: &str = "Warfare";

/// Recount shared drift from the frame. A frame with a warrant that nothing backs
/// drifts by one, and a frame that somebody peeked at by two more.
pub fn quorum_drift_document(ungrounded: i64, peeked: i64, max_drift: i64) -> Value {
    let shape = match (ungrounded, peeked) {
        (1, 0) => "quorum_drift",
        (1, 1) => "quorum_drift_peeked",
        (0, 0) => "quorum_drift_grounded",
        other => panic!("no book is written for {other:?}"),
    };
    book(shape, json!({"max_drift": max_drift}))
}

/// Lock the frame once enough seats sealed it alike. `amounts` may say that
/// somebody `peeked`, besides the amounts that the file itself names.
pub fn quorum_win_document(mut amounts: Value) -> Value {
    let peeked = amounts.drop_key("peeked");
    let shape = match peeked.as_i64() {
        Some(1) => "quorum_win_peeked",
        _ => "quorum_win",
    };
    book(shape, amounts)
}

/// Seal the frame as it lies. An empty frame cannot be sealed.
pub fn quorum_seal_document(empty: bool) -> Value {
    let shape = if empty {
        "quorum_seal_empty"
    } else {
        "quorum_seal"
    };
    book(shape, json!({}))
}
