//! YAML that every reader of a library file understands the same way.
//!
//! Rust reads YAML 1.2, where `No` and `12:30` are text. The Python host reads
//! YAML 1.1, where they are `false` and `750`, so those words are quoted.

use serde::Serialize;
use serde_yaml::Value;

const WORDS: [&str; 11] = [
    "y", "n", "yes", "no", "on", "off", "true", "false", "null", "=", "<<",
];

/// `value` as YAML text.
pub fn to_string<T: Serialize>(value: &T) -> Result<String, String> {
    let mut value = serde_yaml::to_value(value).map_err(|err| err.to_string())?;
    let plain = write(&value)?;
    // The mark finds each such word again in the text. Nothing written uses it.
    let mark = ('\u{e000}'..='\u{f8ff}')
        .find(|mark| !plain.contains(*mark))
        .ok_or("The file uses too many private characters to be written.")?;
    let mut marked = Vec::new();
    tag(&mut value, mark, &mut marked);
    if marked.is_empty() {
        return Ok(plain);
    }
    marked.sort_by_key(|word| std::cmp::Reverse(word.len()));
    marked.dedup();
    let mut text = write(&value)?;
    for word in marked {
        let quoted = format!("'{word}'");
        text = text
            .replace(&format!("'{word}{mark}'"), &quoted)
            .replace(&format!("{word}{mark}"), &quoted);
    }
    Ok(text)
}

/// A file that may be YAML or JSON. YAML refuses JSON's `\ud83d\udc7b`, which is
/// how many programs write an emoji.
pub fn read(text: &str) -> Result<Value, String> {
    if text.trim_start().starts_with('{') {
        if let Ok(value) = serde_json::from_str(text) {
            return Ok(value);
        }
    }
    serde_yaml::from_str(text).map_err(|err| err.to_string())
}

fn write(value: &Value) -> Result<String, String> {
    serde_yaml::to_string(value).map_err(|err| err.to_string())
}

fn tag(value: &mut Value, mark: char, marked: &mut Vec<String>) {
    match value {
        Value::String(text) if misread(text) => {
            marked.push(text.clone());
            text.push(mark);
        }
        Value::Sequence(rows) => rows.iter_mut().for_each(|row| tag(row, mark, marked)),
        Value::Mapping(rows) => {
            *rows = std::mem::take(rows)
                .into_iter()
                .map(|(mut key, mut row)| {
                    tag(&mut key, mark, marked);
                    tag(&mut row, mark, marked);
                    (key, row)
                })
                .collect();
        }
        _ => {}
    }
}

/// Whether YAML 1.1 may read this text as a boolean, a number or a date.
fn misread(text: &str) -> bool {
    let number = text.starts_with(|ch: char| ch.is_ascii_digit() || "+-.".contains(ch))
        && text.contains(|ch: char| ch.is_ascii_digit())
        && text
            .chars()
            .all(|ch| ch.is_ascii_hexdigit() || "_.:+- xotTzZ".contains(ch));
    number || WORDS.contains(&text.to_ascii_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn words_that_yaml_1_1_reads_as_something_else_are_quoted() {
        let held = json!({
            "title": "No",
            "names": ["on", "12:30", "30", "2026-12-28", "1_000", "- 5", "No entry", "3 goblins"],
            "off": {"yes": true, "count": 3},
            "text": "Say No\nor 12:30.",
        });
        let text = to_string(&held).unwrap();
        for line in [
            "title: 'No'",
            "- 'on'",
            "- '12:30'",
            "- '30'",
            "- '2026-12-28'",
            "- '1_000'",
            "- '- 5'",
            "- No entry",
            "- 3 goblins",
            "'off':",
            "  'yes': true",
            "  count: 3",
        ] {
            assert!(text.lines().any(|row| row == line), "{line} in\n{text}");
        }
        let read: serde_json::Value = serde_yaml::from_str(&text).unwrap();
        assert_eq!(read, held);
    }

    #[test]
    fn json_reads_as_json_and_keeps_its_order() {
        let read = read(r#"{"title": "Ghost \ud83d\udc7b", "id": "w"}"#).unwrap();
        assert_eq!(read["title"], "Ghost \u{1f47b}");
        assert_eq!(to_string(&read).unwrap(), "title: Ghost \u{1f47b}\nid: w\n");
    }

    #[test]
    fn a_text_that_holds_the_mark_is_written_as_it_is() {
        let held = json!({"title": "No", "text": "odd \u{e000} sign"});
        let read: serde_json::Value = serde_yaml::from_str(&to_string(&held).unwrap()).unwrap();
        assert_eq!(read, held);
    }
}
