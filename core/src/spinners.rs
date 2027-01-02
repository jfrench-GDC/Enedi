//! A spinner: named parts, some wider than others, and one of them comes up.
//!
//! Each part of a `spin` step has a width, which can be worked out, so a part can
//! grow during a game or close altogether. Later steps ask which part came up the
//! way they ask about a graded result. Parts can also be worth a number.

use std::collections::BTreeSet;

use serde_json::Value;

/// The widest a whole spinner can be.
pub const WIDEST: i64 = 1000;

fn parts(step: &Value) -> &[Value] {
    step["parts"].as_array().map_or(&[], Vec::as_slice)
}

/// Whether what comes up is worth a number, and not only a name.
pub fn worth(step: &Value) -> bool {
    parts(step).iter().any(|part| !part["worth"].is_null())
}

/// How wide the whole spinner is. A width under nothing is no width.
pub fn whole(widths: &[i64]) -> Option<i64> {
    let mut widths = widths.iter().map(|width| (*width).max(0));
    let whole = widths.try_fold(0i64, |sum, width| sum.checked_add(width))?;
    (1..=WIDEST).contains(&whole).then_some(whole)
}

/// The part that holds this place, counted from one.
pub fn part_at(widths: &[i64], mut place: i64) -> Option<usize> {
    widths.iter().position(|width| {
        place -= (*width).max(0);
        place <= 0
    })
}

/// Every part that can come up, for a rule that asks which one did.
pub fn named(step: &Value) -> Vec<String> {
    let ids = parts(step).iter().filter_map(|part| part["id"].as_str());
    ids.map(str::to_string).collect()
}

pub fn faults(step: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut fault = |field: &str, text: &str| out.push((field.to_string(), text.to_string()));
    if parts(step).len() < 2 {
        fault("parts", "a spinner has two parts or more");
    }
    let mut seen = BTreeSet::new();
    for (at, part) in parts(step).iter().enumerate() {
        let id = part["id"].as_str().unwrap_or("");
        if id.is_empty() || !seen.insert(id) {
            let text = "give each part a name of its own";
            fault(&format!("parts.{at}.id"), text);
        }
        if part["width"]["lit"].as_i64().is_some_and(|width| width < 1) {
            fault(&format!("parts.{at}.width"), "this part never comes up");
        }
    }
    let plain = parts(step).iter().map(|part| match &part["width"] {
        Value::Null => Some(1),
        width => width["lit"].as_i64(),
    });
    let plain: Option<Vec<i64>> = plain.collect();
    if plain.is_some_and(|widths| !widths.is_empty() && whole(&widths).is_none()) {
        fault("parts", "all parts together can be up to 1000 wide");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_wider_part_holds_more_places_and_a_closed_one_none() {
        let widths = [3, 0, 1, -2, 2];
        assert_eq!(whole(&widths), Some(6));
        let found: Vec<_> = (1..=6).map(|at| part_at(&widths, at).unwrap()).collect();
        assert_eq!(found, [0, 0, 0, 2, 4, 4]);
        assert_eq!(whole(&[0, 0]), None);
        assert_eq!(whole(&[WIDEST, 1]), None);
        assert_eq!(whole(&[i64::MAX, 1]), None);
    }

    #[test]
    fn a_spinner_that_cannot_turn_says_why() {
        let fields = |parts: Value| -> Vec<String> {
            let rows = faults(&json!({ "parts": parts })).into_iter();
            rows.map(|(field, _)| field).collect()
        };
        assert!(fields(json!([{"id": "red"}, {"id": "blue", "width": {"lit": 2}}])).is_empty());
        assert_eq!(fields(json!([{"id": "red"}])), ["parts"]);
        let twice = json!([{"id": "red"}, {"id": "red", "width": {"lit": 0}}]);
        assert_eq!(fields(twice), ["parts.1.id", "parts.1.width"]);
        let wide =
            json!([{"id": "red", "width": {"lit": 999}}, {"id": "blue", "width": {"lit": 9}}]);
        assert_eq!(fields(wide), ["parts"]);
    }
}
