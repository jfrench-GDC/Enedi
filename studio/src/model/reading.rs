//! Readable Book sections generated from the open rules.
//!
//! `enedi_core::rule_words` writes each sentence from the executable definition.
//! Advice and test results stay beside it. Each remembers the rule it was made
//! against, so only a change to that rule marks it as out of date.

use std::collections::HashSet;

use enedi_core::rule_words;
use rune::TextEdit;
use serde_json::{Value, json};

use super::{Book, BookNote, ReadingSection, Studio};

/// The definitions of a ruleset, as `rule_words::basis` reads them.
fn definitions(book: &Book) -> Value {
    let mut kit = json!(book.kit.tables);
    for kind in ["items", "npcs", "enemies", "puzzles", "tokens"] {
        kit[kind] = json!(book.kit.table(kind));
    }
    json!({
        "mechanics": book.mechanics,
        "characters": book.characters,
        "character": book.character,
        "kit": kit,
        "world": book.world,
    })
}

fn basis(book: &Book, owner: &str) -> String {
    match rule_words::basis(&definitions(book), owner) {
        Value::Null => String::new(),
        basis => rule_words::digest(&basis),
    }
}

/// What earlier versions stored beside a sentence: the rule itself, as text.
fn older_snapshot(book: &Book, owner: &str) -> String {
    let id = owner.split_once('.').map_or("", |(_, id)| id);
    let row = if owner.starts_with("procedures.") {
        book.mechanics
            .get("procedures")
            .and_then(|doc| doc["procedures"].as_array())
            .and_then(|rows| rows.iter().find(|row| row["id"] == id))
    } else if owner.starts_with("rules.") {
        book.mechanics.get(id)
    } else {
        return owner.to_string();
    };
    row.map(Value::to_string).unwrap_or_default()
}

/// The note that remembers which rule an entry's own wording describes.
fn passage(chapter: &str, entry: &str) -> String {
    format!("passage.{chapter}.{entry}")
}

fn titled<'a>(row: &'a Value, keys: &[&str], id: &'a str) -> &'a str {
    keys.iter()
        .filter_map(|key| row[*key].as_str())
        .find(|text| !text.is_empty())
        .unwrap_or(id)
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
        let mechanics = json!(book.mechanics);
        let mut sections = Vec::new();
        let mut seen = HashSet::new();
        let mut add = |id: &str, title: &str, generated: String, owner: String, kind: &str| {
            if id.is_empty() {
                return;
            }
            // Two kinds of row can share an id. The second goes by its owner.
            let id = if seen.insert(id.to_string()) {
                id.to_string()
            } else {
                owner.clone()
            };
            sections.push(ReadingSection {
                id,
                title: title.to_string(),
                generated,
                owner,
                kind: kind.into(),
            });
        };
        for row in mechanics["procedures"]["procedures"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let id = row["id"].as_str().unwrap_or("");
            let title = titled(row, &["label"], id);
            let words = rule_words::procedure(title, row, &mechanics);
            add(id, title, words, format!("procedures.{id}"), "procedure");
        }
        for rule in rule_words::derived(&definitions(book)) {
            let kind = if rule.automatic {
                "automatic"
            } else {
                "derived"
            };
            add(&rule.id, &rule.title, rule.words, rule.owner, kind);
        }
        for (key, value) in &book.mechanics {
            if key != "procedures" && typed_setting(value) {
                let words = rule_words::setting(key, value);
                add(key, key, words, format!("rules.{key}"), "value");
            }
        }
        for row in &book.characters {
            let id = row["id"].as_str().unwrap_or("");
            let title = titled(row, &["name"], id);
            let words = rule_words::row(title, row);
            add(id, title, words, format!("characters.{id}"), "character");
        }
        let fixed = [
            "items", "cards", "tokens", "dice", "enemies", "npcs", "puzzles",
        ];
        let written = book.kit.tables.keys().map(String::as_str);
        let written = written.filter(|kind| !fixed.contains(kind));
        for kind in fixed.into_iter().chain(written) {
            for (id, row) in book.kit.table(kind) {
                let title = titled(row, &["name", "label"], id);
                let words = rule_words::row(title, row);
                add(id, title, words, format!("kit.{kind}.{id}"), "object");
            }
        }
        for bucket in ["climates", "places", "conditions"] {
            for (id, row) in book.world[bucket].as_object().into_iter().flatten() {
                let title = titled(row, &["label", "name"], id);
                let words = rule_words::row(title, row);
                add(id, title, words, format!("world.{bucket}.{id}"), "place");
            }
        }
        sections
    }

    /// The rule a sentence was written against, so a later edit can be seen.
    pub fn section_snapshot(&self, id: &str) -> String {
        self.open_book_doc()
            .zip(self.section_owner(id))
            .map(|(book, owner)| basis(book, &owner))
            .unwrap_or_default()
    }

    fn section_owner(&self, id: &str) -> Option<String> {
        let mut sections = self.generated_reading().into_iter();
        Some(sections.find(|section| section.id == id)?.owner)
    }

    /// The rule one procedure plays, with everything it reads.
    pub fn procedure_basis(&self, id: &str) -> String {
        self.open_book_doc()
            .map(|book| basis(book, &format!("procedures.{id}")))
            .unwrap_or_default()
    }

    /// The last Try It result of a procedure, and whether the rule is still the
    /// one it tested.
    pub fn try_evidence(&self, id: &str) -> Option<(String, bool)> {
        let key = format!("@try.{}.{id}", self.book.as_deref().unwrap_or(""));
        let result = self.drafts.get(&format!("{key}.result"))?.text.clone();
        let tested = &self.drafts.get(&format!("{key}.basis"))?.text;
        (!result.is_empty()).then(|| (result, *tested == self.procedure_basis(id)))
    }

    /// Remember a Try It result with the rule it tested.
    pub fn keep_try_evidence(&mut self, id: &str, result: &str) {
        let key = format!("@try.{}.{id}", self.book.as_deref().unwrap_or(""));
        let tested = self.procedure_basis(id);
        self.draft_mut(&format!("{key}.result")).text = result.into();
        self.draft_mut(&format!("{key}.basis")).text = tested;
    }

    /// Drop a Try It result that does not say which rule it tested. The others
    /// stay, and `try_evidence` says whether each is current.
    pub fn invalidate_try_evidence(&mut self) {
        let prefix = format!("@try.{}.", self.book.as_deref().unwrap_or(""));
        let unknown: Vec<String> = self
            .drafts
            .keys()
            .filter(|key| key.starts_with(&prefix))
            .filter(|key| {
                key.strip_suffix(".result")
                    .is_some_and(|case| !self.drafts.contains_key(&format!("{case}.basis")))
            })
            .cloned()
            .collect();
        for key in unknown {
            self.drafts.remove(&key);
        }
    }

    pub fn advice_text(&self, id: &str) -> String {
        self.book_note(id)
            .map(|note| note.text.clone())
            .unwrap_or_default()
    }

    fn book_note(&self, id: &str) -> Option<&BookNote> {
        let book = self.open_book_doc()?;
        book.advice.iter().find(|note| note.id == id)
    }

    pub fn advice_is_stale(&self, id: &str) -> bool {
        let Some(note) = self.book_note(id).filter(|note| !note.rule.is_empty()) else {
            return false;
        };
        let Some((book, owner)) = self.open_book_doc().zip(self.section_owner(id)) else {
            return true;
        };
        note.rule != basis(book, &owner) && note.rule != older_snapshot(book, &owner)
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
        let text = self
            .drafts
            .get(&format!("@book.note.{id}"))
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        // New advice is about the rule as it is now. Editing a sentence does
        // not say that the author checked it against a changed rule.
        let fresh = self.advice_text(id).trim().is_empty();
        let rule = self.section_snapshot(id);
        self.keep_note(id, Some(text), fresh.then_some(rule));
    }

    /// The author has read the advice again and it fits the rule as it is now.
    pub fn confirm_advice(&mut self, id: &str) {
        let rule = self.section_snapshot(id);
        self.keep_note(id, None, Some(rule));
    }

    fn keep_note(&mut self, id: &str, text: Option<String>, rule: Option<String>) {
        if !self.book_editable() || id.is_empty() {
            return;
        }
        let Some(open) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == open) else {
            return;
        };
        let at = book.advice.iter().position(|note| note.id == id);
        let at = at.unwrap_or_else(|| {
            book.advice.push(BookNote {
                id: id.to_string(),
                text: String::new(),
                rule: String::new(),
            });
            book.advice.len() - 1
        });
        let note = &mut book.advice[at];
        note.text = text.unwrap_or_else(|| note.text.clone());
        note.rule = rule.unwrap_or_else(|| note.rule.clone());
        self.dirty = true;
    }

    /// The rules that an entry's wording describes, as they are now.
    fn passage_basis(&self, chapter: &str, entry: &str) -> String {
        let Some(book) = self.open_book_doc() else {
            return String::new();
        };
        let links = book
            .mechanics
            .get("procedures")
            .map(|doc| &doc["presents"]["studio_book"]);
        let rules: Vec<String> = links
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter(|(_, link)| link["chapter"] == chapter && link["entry"] == entry)
            .map(|(procedure, _)| self.procedure_basis(procedure))
            .collect();
        rules.join(" ")
    }

    /// The wording of this entry was written for the linked rules as they are now.
    pub fn confirm_passage(&mut self, chapter: &str, entry: &str) {
        let rule = self.passage_basis(chapter, entry);
        if !rule.is_empty() {
            self.keep_note(&passage(chapter, entry), None, Some(rule));
        }
    }

    /// Wording that has never been checked against its rule starts out current.
    pub(super) fn first_passage(&mut self, chapter: &str, entry: &str) {
        if self.book_note(&passage(chapter, entry)).is_none() {
            self.confirm_passage(chapter, entry);
        }
    }

    /// Whether a rule this entry describes changed after its wording was checked.
    pub fn passage_is_stale(&self, chapter: &str, entry: &str) -> bool {
        self.book_note(&passage(chapter, entry))
            .is_some_and(|note| note.rule != self.passage_basis(chapter, entry))
    }

    pub fn open_reading(&mut self, kind: &str, id: &str) {
        crate::find::remember(self);
        match kind {
            "procedure" => self.open_named_procedure(id),
            "value" => self.show_engine_values(),
            "character" => self.show_characters(),
            "object" => self.show_kit(),
            "derived" | "automatic" => {
                self.show_engine_values();
                self.draft_mut("@engine.value_section").text = "play".into();
            }
            _ => self.show_world(),
        }
    }
}
