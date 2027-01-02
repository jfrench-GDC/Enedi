//! Several characters roll against each other or against a number, and a score is
//! read off a ladder the author wrote.
//!
//! A `contest` step has each character of a collection throw dice. It keeps
//! everyone in order, only the best, or only those who reached a number, under a
//! name that later steps use like anything else that was picked. A `grade` step
//! holds a number against named bands, from the top of the list down, so a tie, a
//! near miss or a lucky face can have a result of its own.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

/// Who a contest keeps.
pub const KEEP: [&str; 4] = ["all", "best", "worst", "reached"];
/// What happens when the best or the worst place is tied.
pub const TIES: [&str; 4] = ["all", "first", "none", "again"];
/// How dice add up to a score.
pub const MODES: [&str; 4] = ["sum", "highest", "lowest", "successes"];
/// The most times tied characters throw again before the first of them stands.
pub const MOST_ROUNDS: usize = 20;

/// The name that holds the band a score fell in.
pub fn ledger(name: &str) -> String {
    format!("graded.{name}")
}

/// What dice come to.
pub fn score(mode: &str, faces: &[i64], success_at: i64) -> Option<i64> {
    match mode {
        "highest" => Some(faces.iter().copied().max().unwrap_or(0)),
        "lowest" => Some(faces.iter().copied().min().unwrap_or(0)),
        "successes" => i64::try_from(faces.iter().filter(|face| **face >= success_at).count()).ok(),
        _ => faces
            .iter()
            .try_fold(0i64, |sum, face| sum.checked_add(*face)),
    }
}

/// One character's scores: the first throw, then each throw to break a tie.
pub type Scores = Vec<i64>;

/// Everyone's place, best first. Equal scores share a place.
pub fn places(scores: &[Scores], lower_wins: bool) -> Vec<usize> {
    let beats = |a: &Scores, b: &Scores| if lower_wins { a < b } else { a > b };
    scores
        .iter()
        .map(|own| 1 + scores.iter().filter(|other| beats(other, own)).count())
        .collect()
}

/// Who shares the place that is being decided, when more than one does.
pub fn tied(scores: &[Scores], keep: &str, lower_wins: bool) -> Vec<usize> {
    let edge = edge(scores, keep, lower_wins);
    if edge.len() > 1 {
        edge
    } else {
        vec![]
    }
}

fn edge(scores: &[Scores], keep: &str, lower_wins: bool) -> Vec<usize> {
    let places = places(scores, lower_wins);
    let wanted = match keep {
        "best" => places.iter().min(),
        "worst" => places.iter().max(),
        _ => None,
    };
    (0..scores.len())
        .filter(|at| Some(&places[*at]) == wanted)
        .collect()
}

/// Who the contest keeps, in order of place. `reached` says who got to the number.
pub fn kept(
    scores: &[Scores],
    reached: &[bool],
    keep: &str,
    ties: &str,
    lower_wins: bool,
) -> Vec<usize> {
    let places = places(scores, lower_wins);
    let mut rows: Vec<usize> = match keep {
        "best" | "worst" => {
            let edge = edge(scores, keep, lower_wins);
            match ties {
                "none" if edge.len() > 1 => vec![],
                "first" | "again" => edge.into_iter().take(1).collect(),
                _ => edge,
            }
        }
        "reached" => (0..scores.len()).filter(|at| reached[*at]).collect(),
        _ => (0..scores.len()).collect(),
    };
    rows.sort_by_key(|at| places[*at]);
    rows
}

/// What is wrong with the numbers a contest or a grade is written with.
pub fn faults(step: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut fault = |field: &str, text: &str| out.push((field.to_string(), text.to_string()));
    if step["op"] == "contest" {
        for (field, allowed) in [("keep", KEEP), ("ties", TIES), ("mode", MODES)] {
            let given = &step[field];
            if !given.is_null() && !given.as_str().is_some_and(|name| allowed.contains(&name)) {
                fault(field, "choose one of the ways a contest works");
            }
        }
        if step["keep"] == "reached" && step["against"].is_null() {
            fault("against", "say what number they have to reach");
        }
        if step["mode"] == "successes" && step["success_at"].is_null() {
            fault("success_at", "say what face is a success");
        }
        return out;
    }
    let bands = step["bands"].as_array().map(Vec::as_slice);
    let bands = bands.unwrap_or_default();
    if step["value"].is_null() {
        fault("value", "choose the number to grade");
    }
    if bands.is_empty() {
        fault("bands", "add a result");
    }
    let mut seen = BTreeSet::new();
    for (at, band) in bands.iter().enumerate() {
        let id = band["id"].as_str().unwrap_or("");
        if id.is_empty() || !seen.insert(id) {
            fault(
                &format!("bands.{at}.id"),
                "give each result a name of its own",
            );
        }
        let open = band["from"].is_null() && band["when"].is_null();
        if open && at + 1 < bands.len() {
            fault(
                &format!("bands.{at}"),
                "this result takes every score, so the ones below it never come up",
            );
        }
    }
    out
}

/// The bands a step can give, for a rule that asks which one came up.
pub fn bands(step: &Value) -> Vec<(String, String)> {
    let rows = step["bands"].as_array().into_iter().flatten();
    rows.filter_map(|row| {
        let id = row["id"].as_str()?;
        Some((
            id.to_string(),
            row["label"].as_str().unwrap_or(id).to_string(),
        ))
    })
    .collect()
}

/// Every band that the grades before this rule can give, by the grade's name.
pub fn known_bands(step: &Value, known: &mut BTreeMap<String, String>) {
    if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
        let ids: Vec<String> = bands(step).into_iter().map(|(id, _)| id).collect();
        known.insert(ledger(name), json!(ids).to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(scores: &[i64]) -> Vec<Scores> {
        scores.iter().map(|score| vec![*score]).collect()
    }

    #[test]
    fn a_tie_goes_as_the_author_says() {
        let scores = flat(&[4, 9, 2, 9]);
        let none = [false; 4];
        let keep = |keep: &str, ties: &str| kept(&scores, &none, keep, ties, false);
        assert_eq!(places(&scores, false), [3, 1, 4, 1]);
        assert_eq!(keep("best", "all"), [1, 3]);
        assert_eq!(keep("best", "first"), [1]);
        assert!(keep("best", "none").is_empty());
        assert_eq!(keep("worst", "all"), [2]);
        assert_eq!(keep("all", "all"), [1, 3, 0, 2]);
        assert_eq!(kept(&scores, &none, "best", "all", true), [2]);
        assert!(kept(&[], &[], "best", "all", false).is_empty());
    }

    #[test]
    fn a_throw_to_break_a_tie_decides_only_that_tie() {
        let mut scores = flat(&[4, 9, 2, 9]);
        assert_eq!(tied(&scores, "best", false), [1, 3]);
        scores[1].push(1);
        scores[3].push(6);
        assert!(tied(&scores, "best", false).is_empty());
        assert_eq!(kept(&scores, &[false; 4], "best", "again", false), [3]);
        // The first score still decides everyone else's place.
        assert_eq!(places(&scores, false), [3, 2, 4, 1]);
    }

    #[test]
    fn dice_come_to_a_score() {
        let of = |mode: &str| score(mode, &[2, 6, 5], 5);
        assert_eq!(
            [of("sum"), of("highest"), of("lowest"), of("successes")],
            [Some(13), Some(6), Some(2), Some(2)]
        );
        assert_eq!(score("sum", &[i64::MAX, 1], 0), None);
    }

    #[test]
    fn a_band_nobody_can_reach_is_reported() {
        let step = json!({"op": "grade", "value": {"lit": 1}, "bands": [
            {"id": "any"}, {"id": "never", "from": {"lit": 3}}, {"id": "never"}]});
        let at: Vec<String> = faults(&step).into_iter().map(|(at, _)| at).collect();
        assert_eq!(at, ["bands.0", "bands.2.id"]);
    }
}
