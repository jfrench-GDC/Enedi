//! Who sits at the table, and which of them a rule means.
//!
//! An author never writes a character's name into a rule, because the table
//! decides who plays. They say where that seat stands: the one this action is
//! aimed at, the next one round, everyone else. This works that out.

use serde_json::{json, Map, Value};

/// How a rule can name the seats it means.
pub const WHO: [&str; 7] = [
    "target", "next", "previous", "others", "everyone", "team", "rivals",
];

/// The ways that mean several seats at once. The rest find one.
pub fn several(who: &str) -> bool {
    matches!(who, "others" | "everyone" | "team" | "rivals")
}

/// What the rules keep of the seating: the characters, in the order they sit.
pub fn seating(kept: &Value, seats: &[String]) -> Value {
    let mut seating = kept.as_object().cloned().unwrap_or_else(Map::new);
    let out = seating.get("out").cloned().unwrap_or_default();
    let plays = |seat: &&String| !out.as_array().is_some_and(|out| out.contains(&json!(seat)));
    let order: Vec<&String> = seats.iter().filter(plays).collect();
    seating.insert("order".into(), json!(order));
    Value::Object(seating)
}

/// The characters in the order they sit. A table that keeps no seating uses the
/// seats it was given.
pub fn order(seating: &Value, seats: &[String]) -> Vec<String> {
    match seating["order"].as_array() {
        Some(rows) => rows
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        None => seats.to_vec(),
    }
}

/// The seats a rule could mean, nearest first. A rule for one seat takes the
/// first that fits, and a rule for several takes each that does.
pub fn meant(who: &str, order: &[String], actor: &str, aim: &str, teams: &Value) -> Vec<String> {
    let mate = |seat: &String| !teams[actor].is_null() && teams[actor] == teams[seat];
    let at = order.iter().position(|seat| seat == actor);
    let from = at.map_or(0, |at| at + 1);
    let round = |back: bool| -> Vec<String> {
        let mut seats: Vec<String> = (0..order.len())
            .map(|step| order[(from + step) % order.len()].clone())
            .filter(|seat| seat != actor)
            .collect();
        if back {
            seats.reverse();
        }
        seats
    };
    let sits = |name: &str| -> Vec<String> {
        order.iter().filter(|seat| *seat == name).cloned().collect()
    };
    match who {
        "target" => sits(aim),
        "next" | "others" => round(false),
        "previous" => round(true),
        "team" => round(false).into_iter().filter(mate).collect(),
        "rivals" => round(false)
            .into_iter()
            .filter(|seat| !mate(seat))
            .collect(),
        "everyone" => {
            let mut seats = sits(actor);
            seats.extend(round(false));
            seats
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn four() -> Vec<String> {
        ["a", "b", "c", "d"].map(String::from).to_vec()
    }

    #[test]
    fn a_seat_is_found_by_where_it_sits() {
        let of =
            |who: &str| meant(who, &four(), "c", "a", &json!({"a": 1, "c": 1, "d": 2})).join("");
        assert_eq!(of("next"), "dab");
        assert_eq!(of("previous"), "bad");
        assert_eq!(of("team"), "a");
        assert_eq!(of("rivals"), "db");
        assert_eq!(of("others"), "dab");
        assert_eq!(of("everyone"), "cdab");
        assert_eq!(of("target"), "a");
        assert_eq!(of("somebody"), "");
    }

    #[test]
    fn nobody_outside_the_table_is_meant() {
        assert!(meant("target", &four(), "a", "ogre", &Value::Null).is_empty());
        assert!(meant("next", &["a".into()], "a", "", &Value::Null).is_empty());
        assert!(meant("others", &[], "a", "", &Value::Null).is_empty());
    }

    #[test]
    fn a_kept_seating_wins_over_the_seats_a_request_names() {
        let kept = seating(&json!({"more": 1}), &["b".into(), "a".into()]);
        assert_eq!(kept["more"], 1);
        assert_eq!(order(&kept, &four()), ["b", "a"]);
        assert_eq!(order(&Value::Null, &four()), four());
    }
}
