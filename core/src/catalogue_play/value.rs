//! Reading saved catalogue data the way the tables that wrote it did.
//!
//! These saves were written by the Python host, so an absent field, an empty
//! one and a zero all mean "not set" in most places.

use serde_json::{Map, Value};

pub(crate) fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(rows) => !rows.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// A field as the text a player reads. Unset is empty.
pub(crate) fn raw_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(true) => "True".into(),
        Value::Number(number) if number.as_f64() != Some(0.0) => number.to_string(),
        _ => String::new(),
    }
}

pub(crate) fn text(value: &Value) -> String {
    raw_text(value).trim().to_string()
}

/// A whole number, or zero when the field holds none.
pub(crate) fn whole(value: &Value) -> i64 {
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|n| n as i64))
            .unwrap_or(0),
        Value::Bool(flag) => i64::from(*flag),
        Value::String(text) => text.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

pub(crate) fn rows(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// Every entry as an id.
pub(crate) fn ids(value: &Value) -> Vec<String> {
    rows(value).iter().map(raw_text).collect()
}

pub(crate) fn has(list: &[String], id: &str) -> bool {
    list.iter().any(|row| row == id)
}

pub(crate) fn fields(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// The object at `key`, made when it is missing or something else.
pub(crate) fn object_at<'a>(value: &'a mut Value, key: &str) -> &'a mut Value {
    if !value.is_object() {
        *value = Value::Object(Map::new());
    }
    let slot = &mut value[key];
    if !slot.is_object() {
        *slot = Value::Object(Map::new());
    }
    slot
}

/// The first of two texts that says something.
pub(crate) fn either(first: String, second: impl Into<String>) -> String {
    if first.is_empty() {
        second.into()
    } else {
        first
    }
}

/// A name quoted the way refusals have always quoted it.
pub(crate) fn quoted(text: &str) -> String {
    let mark = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(mark);
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch == mark => {
                out.push('\\');
                out.push(ch);
            }
            ch => out.push(ch),
        }
    }
    out.push(mark);
    out
}

pub(crate) fn sentence_end(text: &str) -> bool {
    text.ends_with(['.', '!', '?'])
}

pub(crate) fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + chars.as_str()
    })
}

fn word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// Whether `word` stands in `line` on its own, not inside a longer word.
pub(crate) fn names_word(line: &str, word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    let starts = word.chars().next().is_some_and(word_char);
    let ends = word.chars().next_back().is_some_and(word_char);
    line.match_indices(word).any(|(at, _)| {
        let before = line[..at].chars().next_back().is_some_and(word_char);
        let after = line[at + word.len()..]
            .chars()
            .next()
            .is_some_and(word_char);
        before != starts && after != ends
    })
}

/// The lowercase words of a name, without its article.
pub(crate) fn place_words(name: &str) -> Vec<String> {
    name.to_lowercase()
        .split(|ch: char| !(ch.is_ascii_lowercase() || ch.is_ascii_digit()))
        .filter(|word| !word.is_empty() && !matches!(*word, "the" | "a" | "an"))
        .map(str::to_string)
        .collect()
}

/// Take a field off a sheet or a scene.
pub(crate) fn drop_key(data: &mut Value, key: &str) {
    if let Some(data) = data.as_object_mut() {
        data.shift_remove(key);
    }
}
