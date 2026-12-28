//! A book's ruling sentences and the sections that hold them.

use super::*;

impl Studio {
    pub(super) fn seed_ruling_drafts(&mut self) {
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter().find(|book| book.id == book_id) else {
            return;
        };
        let rows: Vec<_> = book
            .ruling_sections
            .iter()
            .map(|section| {
                (
                    section.id.clone(),
                    section.title.clone(),
                    section.sentence.clone(),
                )
            })
            .collect();
        for (id, title, sentence) in rows {
            let title_key = format!("ruling-title-{book_id}-{id}");
            let line_key = format!("ruling-line-{book_id}-{id}");
            self.drafts
                .entry(title_key)
                .or_insert_with(|| TextEdit::new(&title));
            self.drafts
                .entry(line_key)
                .or_insert_with(|| TextEdit::new(&sentence));
        }
    }

    pub fn rename_ruling_section(&mut self, id: &str, title: String) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let title = title.trim().chars().take(80).collect::<String>();
        if title.is_empty() {
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(section) = book
            .ruling_sections
            .iter_mut()
            .find(|section| section.id == id)
        else {
            return;
        };
        if section.title == title {
            return;
        }
        section.title = title;
        book.ruling_custom = true;
        self.dirty = true;
    }

    pub fn set_ruling_sentence(&mut self, id: &str, sentence: String) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let sentence = sentence.trim().chars().take(500).collect::<String>();
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(section) = book
            .ruling_sections
            .iter_mut()
            .find(|section| section.id == id)
        else {
            return;
        };
        if section.sentence == sentence {
            return;
        }
        section.sentence = sentence;
        book.ruling_custom = true;
        self.dirty = true;
    }

    pub fn move_ruling_section(&mut self, id: &str, delta: isize) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(index) = book
            .ruling_sections
            .iter()
            .position(|section| section.id == id)
        else {
            return;
        };
        let next = index as isize + delta;
        if next < 0 || next >= book.ruling_sections.len() as isize {
            return;
        }
        book.ruling_sections.swap(index, next as usize);
        book.ruling_custom = true;
        self.dirty = true;
    }

    pub fn add_ruling_section(&mut self) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let mut n = 1u32;
        let id = loop {
            let candidate = if n == 1 {
                "group".to_string()
            } else {
                format!("group-{n}")
            };
            if !book
                .ruling_sections
                .iter()
                .any(|section| section.id == candidate)
            {
                break candidate;
            }
            n += 1;
        };
        book.ruling_sections.push(RulingSection {
            id: id.clone(),
            title: "New group".into(),
            sentence: String::new(),
            fields: Vec::new(),
            runs: true,
        });
        book.ruling_custom = true;
        self.dirty = true;
        self.seed_ruling_drafts();
        self.show_flash("Group added.");
    }

    pub fn remove_ruling_section(&mut self, id: &str) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if book.ruling_sections.len() <= 1 {
            self.show_flash("Keep at least one group.");
            return;
        }
        let before = book.ruling_sections.len();
        book.ruling_sections.retain(|section| section.id != id);
        if book.ruling_sections.len() == before {
            return;
        }
        book.ruling_custom = true;
        self.dirty = true;
        self.show_flash("Group removed. Its values are listed under Other.");
    }

    pub fn move_ruling_field(&mut self, key: &str, to: &str) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if !book.ruling_sections.iter().any(|section| section.id == to) {
            return;
        }
        let existing = book.ruling_sections.iter().find_map(|section| {
            section
                .fields
                .iter()
                .find(|field| field.key == key)
                .cloned()
        });
        let inferred = book
            .mechanics
            .get(key)
            .map(|value| match value {
                serde_json::Value::Bool(_) => "bool",
                serde_json::Value::Number(_) => "int",
                serde_json::Value::Array(rows) if rows.iter().all(serde_json::Value::is_string) => {
                    "lines"
                }
                serde_json::Value::Object(map)
                    if !map.is_empty() && map.values().all(serde_json::Value::is_number) =>
                {
                    "map"
                }
                _ => "text",
            })
            .unwrap_or("text");
        let already = book
            .ruling_sections
            .iter()
            .find(|section| section.id == to)
            .is_some_and(|section| section.fields.iter().any(|field| field.key == key));
        if already {
            return;
        }
        for section in &mut book.ruling_sections {
            section.fields.retain(|field| field.key != key);
        }
        let field = existing.unwrap_or_else(|| {
            let words = key.replace('_', " ");
            let mut chars = words.chars();
            let label = match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => key.to_string(),
            };
            RulingField {
                key: key.to_string(),
                label,
                kind: inferred.to_string(),
            }
        });
        if let Some(section) = book
            .ruling_sections
            .iter_mut()
            .find(|section| section.id == to)
        {
            section.fields.push(field);
        }
        book.ruling_custom = true;
        self.dirty = true;
    }

    pub fn set_book_name(&mut self, name: String) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let trimmed = name.trim().to_string();
        if trimmed.is_empty() || trimmed.chars().count() > 80 {
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if book.name == trimmed {
            return;
        }
        book.name = trimmed;
        self.dirty = true;
    }

    pub fn open_rules_book(&mut self, id: &str) {
        let changed = self.book.as_deref() != Some(id);
        if changed && !self.keep_rules_draft() {
            return;
        }
        self.surface = Surface::Rules;
        self.book = Some(id.to_string());
        if changed {
            crate::chargen::leave(self);
            self.drafts.remove("chargen-library-pick");
            self.seed_rules_rail();
            self.designer.enter_book();
            self.pending_delete = None;
        }
        let chapter = self
            .books
            .iter()
            .find(|b| b.id == id)
            .and_then(|b| b.chapters.first().map(|c| c.id.clone()))
            .unwrap_or_default();
        self.open_chapter(&chapter);
        if let Some(tool) = self.design_pick.take() {
            self.open_design_tool(tool);
        }
    }

    pub(super) fn keep_rules_draft(&mut self) -> bool {
        let Some(book) = self.open_book_doc() else {
            return true;
        };
        match self.rules_with_drafts(book) {
            Ok(draft) => {
                if let Some(stored) = self.books.iter_mut().find(|book| book.id == draft.id) {
                    *stored = draft;
                }
                true
            }
            Err(error) => {
                self.status = error;
                false
            }
        }
    }
}
