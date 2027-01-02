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
    let bonds = rows(&journey["bonds"]).map(|row| {
        let worth = match (row["over"] == true, row["left"].as_i64()) {
            (true, _) => "over".to_string(),
            (_, Some(1)) => format!("{}, 1 turn left", row["amount"]),
            (_, Some(left)) => format!("{}, {left} turns left", row["amount"]),
            _ => row["amount"].to_string(),
        };
        let words = match text(row, "words").as_str() {
            "" => String::new(),
            words => format!(": {words}"),
        };
        let (label, by, about) = (text(row, "label"), text(row, "by"), text(row, "about"));
        format!("{label}, {by} with {about} ({worth}){words}")
    });
    let dues = rows(&journey["dues"]).map(|row| {
        let parts = rows(&row["parts"]).map(|part| match part["from"] == part["to"] {
            true => format!("{} {}", part["from"], text(part, "who")),
            false => format!("{} to {} {}", part["from"], part["to"], text(part, "who")),
        });
        let parts: Vec<String> = parts.collect();
        format!(
            "{}: {}, of {}",
            text(row, "label"),
            parts.join(", "),
            row["sides"]
        )
    });
    vec![
        ("Careers", own("careers")),
        ("Learned", own("advances")),
        ("Getting better", own("marks")),
        ("Going on now", own("conflicts")),
        ("Work in hand", own("projects")),
        ("Time away", own("away")),
        ("Powers", own("powers")),
        ("Held now", own("held")),
        ("Worked out", own("designs")),
        ("Bonds", bonds.collect()),
        ("Called in by", dues.collect()),
        ("Injuries", own("injuries")),
        ("Life and death", own("fates")),
        ("Who came before", own("line")),
        ("The story so far", story.collect()),
        ("Who speaks next", voices.collect()),
        ("Ruled here before", rulings.collect()),
    ]
}
