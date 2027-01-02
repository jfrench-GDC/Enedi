//! Actions that are only begun when they can be finished.
//!
//! `whole: true` on a procedure asks for any way to finish it. `whole: {"most":
//! [...]}` also asks for the best way, by the first measure, then by the next where
//! that one is even. The search in `executor/ahead.rs` goes by what is here.

use serde_json::Value;

/// How many answers one look ahead tries. What is left over stays open.
pub const LOOKS: usize = 300;

pub const NO_WAY: &str = "There is no way to finish this now";

/// The steps a look ahead goes through. Any other holds dice, hidden cards or
/// somebody else's choice, and a player may not be told what those would do.
pub const CLEAR: &[&str] = &[
    "read",
    "compare",
    "set",
    "adjust",
    "condition",
    "choice",
    "call",
    "repeat",
    "branch",
    "commit",
    "cancel",
    "move",
    "place",
    "amend",
    "face",
    "exhaust",
    "ready",
    "token_transfer",
    "token_face",
    "token_return",
    "effect",
    "emit",
    "end",
    "advance",
    "unlock",
    "target",
    "turn",
    "gather",
    "select",
    "recheck",
    "grade",
    "pay",
    "pot",
];

/// How a look ahead ends. A later one is better, and what nobody can know yet
/// counts as good.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum End {
    Fails,
    Done(Vec<i64>),
    Open,
}

pub fn wanted(rule: &Value) -> bool {
    *rule == true || rule.is_object()
}

/// What makes one way of finishing better than another.
pub fn measures(rule: &Value) -> Vec<&Value> {
    rule["most"].as_array().into_iter().flatten().collect()
}

/// Whether a question about a collection takes exactly one of it.
pub fn picks_one(limits: &Value) -> bool {
    limits["least"] == 1 && limits["most"] == 1 && limits["how"] == "some"
}

/// The answers that stay: the best of those that finish, and those nobody can judge.
pub fn keep(ends: &[End]) -> Vec<bool> {
    let best = ends.iter().filter(|end| matches!(end, End::Done(_))).max();
    ends.iter()
        .map(|end| *end == End::Open || Some(end) == best)
        .collect()
}

/// An answer that was left out because it leads nowhere cannot be given either.
pub fn require_open(session: &Value, choice: &Value) -> Result<(), String> {
    let pause = &session["pause"];
    let picked = choice["picked"].as_array().map(Vec::as_slice);
    let Some([picked]) = picked.filter(|_| pause["whole"] == true) else {
        return Ok(());
    };
    let mut open = pause["options"].as_array().into_iter().flatten();
    match open.any(|row| row["id"] == *picked) {
        true => Ok(()),
        false => Err(NO_WAY.into()),
    }
}

/// The actions of a book that have to be finished once begun.
pub fn actions(document: &Value) -> impl Iterator<Item = &Value> {
    let rows = document["procedures"].as_array().into_iter().flatten();
    rows.filter(|row| wanted(&row["whole"]))
}

pub fn faults(rule: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some(map) = rule.as_object() else {
        if !rule.is_null() && !rule.is_boolean() {
            out.push((
                "whole".into(),
                "this is on, off or a list of measures".into(),
            ));
        }
        return out;
    };
    for key in map.keys().filter(|key| *key != "most") {
        out.push((format!("whole.{key}"), format!("unknown field {key}")));
    }
    if measures(rule).is_empty() {
        out.push((
            "whole.most".into(),
            "say what the best way has most of".into(),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_way_stays_and_so_does_what_nobody_can_judge() {
        let done = |reached: &[i64]| End::Done(reached.to_vec());
        let ends = [
            done(&[2, 3]),
            End::Fails,
            done(&[2, 5]),
            End::Open,
            done(&[1, 9]),
        ];
        assert_eq!(keep(&ends), [false, false, true, true, false]);
        assert_eq!(keep(&[End::Fails]), [false]);
        // With nothing to measure, every way that finishes is as good.
        assert_eq!(
            keep(&[done(&[]), End::Fails, done(&[])]),
            [true, false, true]
        );
    }
}
