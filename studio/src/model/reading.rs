//! Readable Book sections generated from the open rules.
//!
//! Each sentence is read from the executable definition. Advice stays beside it.

use std::collections::HashSet;

use rune::TextEdit;

use super::{BookNote, ReadingSection, Studio};

/// A readable sentence from the procedure's own steps. Advice is not part of it.
fn procedure_sentence(title: &str, row: &serde_json::Value) -> String {
    let steps = row
        .get("steps")
        .and_then(|value| value.as_array())
        .map(|rows| {
            rows.iter()
                .map(step_sentence)
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if steps.is_empty() {
        format!("{title}.")
    } else {
        format!("{title}: {}.", steps.join("; "))
    }
}

fn step_sentence(step: &serde_json::Value) -> String {
    let op = step
        .get("op")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    match op {
        "set" => {
            let name = step
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or("a value");
            format!("sets {name} to {}", literal(step.get("value")))
        }
        "roll" => {
            let count = step
                .get("count")
                .and_then(|value| value.get("lit"))
                .and_then(|value| value.as_i64())
                .unwrap_or(1);
            let sides = step
                .get("sides")
                .and_then(|value| value.as_i64())
                .unwrap_or(0);
            if sides > 0 {
                format!("rolls {count}d{sides}")
            } else {
                "rolls".into()
            }
        }
        "compare" => format!(
            "compares {} with {}",
            literal(step.get("left")),
            literal(step.get("right"))
        ),
        "adjust" => {
            let resource = step
                .get("resource")
                .and_then(|value| value.as_str())
                .unwrap_or("a resource");
            format!("adjusts {resource}")
        }
        "" => String::new(),
        other => other.to_string(),
    }
}

fn literal(value: Option<&serde_json::Value>) -> String {
    let Some(value) = value else {
        return "a value".into();
    };
    if let Some(lit) = value.get("lit") {
        return lit.to_string();
    }
    if let Some(name) = value.get("ref").and_then(|item| item.as_str()) {
        return name.to_string();
    }
    value.to_string()
}

pub(crate) fn typed_setting(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Bool(_) => true,
        serde_json::Value::Number(number) => number.is_i64(),
        serde_json::Value::String(text) => dice_notation(text),
        serde_json::Value::Array(items) => items.iter().all(|item| item.is_string()),
        serde_json::Value::Object(map) => {
            !map.is_empty() && map.values().all(|item| item.as_i64().is_some())
        }
        serde_json::Value::Null => false,
    }
}

fn dice_notation(text: &str) -> bool {
    let Some((count, sides)) = text.split_once('d') else {
        return false;
    };
    count.chars().all(|ch| ch.is_ascii_digit())
        && sides.chars().all(|ch| ch.is_ascii_digit())
        && !count.is_empty()
        && !sides.is_empty()
        && count.parse::<u32>().unwrap_or(0) >= 1
        && sides.parse::<u32>().unwrap_or(0) >= 2
}

impl Studio {
    /// Generated book sections. Each one names the entity it was read from.
    pub fn generated_reading(&self) -> Vec<ReadingSection> {
        let Some(book) = self.open_book_doc() else {
            return Vec::new();
        };
        let mut sections = Vec::new();
        let mut seen = HashSet::new();
        if let Some(rows) = book
            .mechanics
            .get("procedures")
            .and_then(|doc| doc.get("procedures"))
            .and_then(|value| value.as_array())
        {
            for row in rows {
                let id = row.get("id").and_then(|value| value.as_str()).unwrap_or("");
                if id.is_empty() || !seen.insert(id.to_string()) {
                    continue;
                }
                let title = row
                    .get("label")
                    .and_then(|value| value.as_str())
                    .filter(|text| !text.is_empty())
                    .unwrap_or(id);
                sections.push(ReadingSection {
                    id: id.to_string(),
                    title: title.to_string(),
                    generated: procedure_sentence(title, row),
                    owner: format!("procedures.{id}"),
                    kind: "procedure".into(),
                });
            }
        }
        for (key, value) in &book.mechanics {
            if key == "procedures" || !typed_setting(value) || !seen.insert(key.clone()) {
                continue;
            }
            sections.push(ReadingSection {
                id: key.clone(),
                title: key.clone(),
                generated: format!("{key} starts at {value}."),
                owner: format!("rules.{key}"),
                kind: "value".into(),
            });
        }
        for character in &book.characters {
            let id = character
                .get("id")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            if id.is_empty() || !seen.insert(id.to_string()) {
                continue;
            }
            let title = character
                .get("name")
                .and_then(|value| value.as_str())
                .filter(|text| !text.is_empty())
                .unwrap_or(id);
            sections.push(ReadingSection {
                id: id.to_string(),
                title: title.to_string(),
                generated: format!("{title} is read from characters.{id}."),
                owner: format!("characters.{id}"),
                kind: "character".into(),
            });
        }
        for kind in [
            "items", "cards", "tokens", "dice", "enemies", "npcs", "puzzles",
        ] {
            for (id, row) in book.kit.table(kind) {
                if id.is_empty() || !seen.insert(id.clone()) {
                    continue;
                }
                let title = row
                    .get("name")
                    .or_else(|| row.get("label"))
                    .and_then(|value| value.as_str())
                    .filter(|text| !text.is_empty())
                    .unwrap_or(id);
                sections.push(ReadingSection {
                    id: id.clone(),
                    title: title.to_string(),
                    generated: format!("{title} is read from kit.{kind}.{id}."),
                    owner: format!("kit.{kind}.{id}"),
                    kind: "object".into(),
                });
            }
        }
        if let Some(world) = book.world.as_object() {
            for bucket in ["climates", "places", "conditions"] {
                let Some(rows) = world.get(bucket).and_then(|value| value.as_object()) else {
                    continue;
                };
                for (id, row) in rows {
                    if id.is_empty() || !seen.insert(id.clone()) {
                        continue;
                    }
                    let title = row
                        .get("label")
                        .or_else(|| row.get("name"))
                        .and_then(|value| value.as_str())
                        .filter(|text| !text.is_empty())
                        .unwrap_or(id);
                    sections.push(ReadingSection {
                        id: id.clone(),
                        title: title.to_string(),
                        generated: format!("{title} is read from world.{bucket}.{id}."),
                        owner: format!("world.{bucket}.{id}"),
                        kind: "place".into(),
                    });
                }
            }
        }
        sections
    }

    /// The rule a sentence was written against, so a later edit can be seen.
    pub fn section_snapshot(&self, id: &str) -> String {
        let Some(book) = self.open_book_doc() else {
            return String::new();
        };
        if let Some(row) = book
            .mechanics
            .get("procedures")
            .and_then(|doc| doc.get("procedures"))
            .and_then(|value| value.as_array())
            .and_then(|rows| {
                rows.iter()
                    .find(|row| row.get("id").and_then(|value| value.as_str()) == Some(id))
            })
        {
            return serde_json::to_string(row).unwrap_or_default();
        }
        if let Some(value) = book.mechanics.get(id).filter(|value| typed_setting(value)) {
            return serde_json::to_string(value).unwrap_or_default();
        }
        self.generated_reading()
            .into_iter()
            .find(|section| section.id == id)
            .map(|section| section.owner)
            .unwrap_or_default()
    }

    /// A changed rule drops the Try It result that belonged to the previous rule.
    pub fn invalidate_try_evidence(&mut self) {
        let prefix = format!("@try.{}.", self.book.as_deref().unwrap_or(""));
        self.drafts
            .retain(|key, _| !(key.starts_with(&prefix) && key.ends_with(".result")));
    }

    pub fn advice_text(&self, id: &str) -> String {
        self.open_book_doc()
            .and_then(|book| book.advice.iter().find(|note| note.id == id))
            .map(|note| note.text.clone())
            .unwrap_or_default()
    }

    pub fn advice_is_stale(&self, id: &str) -> bool {
        let rule = self
            .open_book_doc()
            .and_then(|book| book.advice.iter().find(|note| note.id == id))
            .map(|note| note.rule.clone())
            .unwrap_or_default();
        !rule.is_empty() && rule != self.section_snapshot(id)
    }

    pub fn seed_book_notes(&mut self) {
        let notes: Vec<(String, String)> = self
            .generated_reading()
            .into_iter()
            .map(|section| (section.id.clone(), self.advice_text(&section.id)))
            .collect();
        for (id, text) in notes {
            let key = format!("@book.note.{id}");
            if !self.drafts.contains_key(&key) {
                self.drafts.insert(key, TextEdit::new(&text));
            }
        }
    }

    /// Store the author's sentence. The procedure document is left alone.
    pub fn write_book_note(&mut self, id: &str) {
        if !self.book_editable() || id.is_empty() {
            return;
        }
        let text = self
            .drafts
            .get(&format!("@book.note.{id}"))
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let snapshot = self.section_snapshot(id);
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        if let Some(note) = book.advice.iter_mut().find(|note| note.id == id) {
            note.text = text;
        } else {
            book.advice.push(BookNote {
                id: id.to_string(),
                text,
                rule: snapshot,
            });
        }
        self.dirty = true;
    }

    pub fn open_reading(&mut self, kind: &str, id: &str) {
        crate::find::remember(self);
        match kind {
            "procedure" => self.open_named_procedure(id),
            "value" => self.show_engine_values(),
            "character" => self.show_characters(),
            "object" => self.show_kit(),
            _ => self.show_world(),
        }
    }
}
