//! What the table has told and ruled so far, as lines a play screen shows.
use serde_json::Value;

fn rows(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// Titles and their lines, from the journey part of a seat's own screen.
pub fn lines(journey: &Value) -> Vec<(&'static str, Vec<String>)> {
    let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_string();
    let story = rows(&journey["story"]).map(|row| {
        let open = if row["stands"] == true {
            ""
        } else {
            ", not agreed"
        };
        let (label, words) = (text(row, "label"), text(row, "words"));
        format!("{label}: {words} ({}{open})", text(row, "by"))
    });
    let voices = rows(&journey["voices"])
        .map(|row| format!("{}: {}", text(row, "scene"), text(row, "seat")));
    let rulings = rows(&journey["rulings"])
        .map(|row| format!("{}: {}", text(row, "tried"), text(row, "terms")));
    let own = |key: &str| {
        let lines = rows(&journey[key]).filter_map(|row| row.as_str().map(str::to_string));
        lines.collect::<Vec<String>>()
    };
    vec![
        ("Injuries", own("injuries")),
        ("Life and death", own("fates")),
        ("Who came before", own("line")),
        ("The story so far", story.collect()),
        ("Who speaks next", voices.collect()),
        ("Ruled here before", rulings.collect()),
    ]
}
