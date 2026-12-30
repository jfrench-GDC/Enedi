//! The kit of a rule set: its kinds and its entries.

use super::*;

impl Studio {
    pub fn show_kit(&mut self) {
        self.enter_surface(Surface::Rules);
        self.rest_rules_nav();
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = true;
        if self.kit_kind.is_empty() {
            self.kit_kind = "items".into();
        }
        self.selection = Selection::None;
        self.card_slot = None;
        self.open_kit_kind(&self.kit_kind.clone());
        // The template detail comes first. The face designer is a step in from it.
        self.draft_mut("@kit.face").text.clear();
    }

    pub fn open_kit_kind(&mut self, kind: &str) {
        let allowed = self
            .open_book_doc()
            .map(|book| book.kit.has_kind(kind))
            .unwrap_or_else(|| RulesKit::KINDS.iter().any(|(id, _)| *id == kind));
        let kind = if allowed { kind } else { "items" };
        self.kit = true;
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.overview = false;
        self.kit_kind = kind.into();
        self.card_slot = None;
        self.ensure_kit_face(kind);
        let first = self
            .open_book_doc()
            .map(|book| book.kit.table(kind).keys().next().cloned())
            .flatten();
        self.selection = match (self.book.clone(), first) {
            (Some(book), Some(id)) => {
                let _ = book;
                Selection::KitEntry {
                    kind: kind.into(),
                    id,
                }
            }
            _ => Selection::None,
        };
        self.load_fields();
    }

    pub fn select_kit_entry(&mut self, kind: &str, id: &str) {
        self.kit = true;
        self.kit_kind = kind.into();
        self.selection = Selection::KitEntry {
            kind: kind.into(),
            id: id.into(),
        };
        self.load_fields();
    }

    pub fn add_kit_entry(&mut self) {
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let kind = self.kit_kind.clone();
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        let base = format!("new-{}", kind.trim_end_matches('s'));
        let mut n = 1u32;
        let id = loop {
            let candidate = if n == 1 {
                base.clone()
            } else {
                format!("{base}-{n}")
            };
            if !book.kit.table(&kind).contains_key(&candidate) {
                break candidate;
            }
            n += 1;
        };
        let label = book.kit.kind_label(&kind);
        let editor = book.kit.kind_editor(&kind);
        let fields = book.kit.kind_fields(&kind);
        let mut row = serde_json::json!({
            "id": id,
            "name": format!("New {label}"),
        });
        match editor.as_str() {
            "enemies" => {
                row["hp"] = 8.into();
                if book.older_family() == "storyteller" {
                    row["pool"] = 4.into();
                    row["soak"] = 1.into();
                } else {
                    row["ac"] = 12.into();
                    row["damage"] = "1d6".into();
                }
            }
            "tokens" => {
                row["type"] = "token".into();
            }
            "items" => {
                row["kind"] = "tool".into();
            }
            _ => {
                for field in &fields {
                    if matches!(field.as_str(), "art" | "notes" | "name" | "id") {
                        continue;
                    }
                    if row.get(field).is_none() {
                        row[field] = "".into();
                    }
                }
            }
        }
        book.kit.table_mut(&kind).insert(id.clone(), row);
        self.dirty = true;
        self.select_kit_entry(&kind, &id);
        self.status = "Added. Save the ruleset.".into();
    }

    pub fn remove_kit_entry(&mut self, kind: &str, id: &str) {
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        book.kit.table_mut(kind).remove(id);
        self.dirty = true;
        if matches!(&self.selection, Selection::KitEntry { kind: k, id: i } if k == kind && i == id)
        {
            self.open_kit_kind(kind);
        }
    }

    pub fn duplicate_kit_entry(&mut self) {
        let Selection::KitEntry { kind, id } = self.selection.clone() else {
            return;
        };
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        let Some(row) = book.kit.table(&kind).get(&id).cloned() else {
            return;
        };
        let new_id = free_kit_table_id(book.kit.table(&kind), &format!("{id}-copy"));
        let mut row = row;
        if let Some(obj) = row.as_object_mut() {
            obj.insert("id".into(), new_id.clone().into());
            if let Some(name) = obj.get("name").and_then(|v| v.as_str()) {
                obj.insert("name".into(), format!("{name} copy").into());
            }
        }
        book.kit.table_mut(&kind).insert(new_id.clone(), row);
        self.dirty = true;
        self.select_kit_entry(&kind, &new_id);
        self.show_flash("Duplicated template.");
    }

    pub fn rename_kit_entry_id(&mut self) {
        let Selection::KitEntry { kind, id } = self.selection.clone() else {
            return;
        };
        let new_id = self
            .drafts
            .get("kit-entry-id")
            .map(|edit| edit.text.trim().to_string())
            .unwrap_or_default();
        if new_id == id {
            return;
        }
        if !valid_kit_entry_id(&new_id) {
            self.show_flash("Id must be a short slug: a-z, 0-9, hyphens.");
            return;
        }
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        if book.kit.table(&kind).contains_key(&new_id) {
            self.show_flash("That id is already in this library.");
            return;
        }
        let Some(mut row) = book.kit.table_mut(&kind).remove(&id) else {
            return;
        };
        if let Some(obj) = row.as_object_mut() {
            obj.insert("id".into(), new_id.clone().into());
        }
        book.kit.table_mut(&kind).insert(new_id.clone(), row);
        self.dirty = true;
        self.selection = Selection::KitEntry { kind, id: new_id };
        self.load_fields();
        self.show_flash("Renamed template id.");
    }

    pub fn kit_filter_matches(&self, id: &str, label: &str) -> bool {
        let needle = self.kit_filter.text.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return true;
        }
        id.to_ascii_lowercase().contains(&needle) || label.to_ascii_lowercase().contains(&needle)
    }

    /// Add a custom kit library (Spells, Species, …) to the open ruleset.
    pub fn add_kit_kind(&mut self, id: &str, label: &str) {
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        let kid = slug(id);
        if kid.is_empty() {
            self.show_flash("Give the library a short id.");
            return;
        }
        if book.kit.has_kind(&kid) {
            self.open_kit_kind(&kid);
            return;
        }
        let mut specs = book.kit.kind_specs();
        let title = if label.trim().is_empty() {
            kid.replace('-', " ")
        } else {
            label.trim().to_string()
        };
        specs.push(KitKindSpec {
            id: kid.clone(),
            label: title,
            editor: "generic".into(),
            fields: vec![
                "summary".into(),
                "text".into(),
                "tags".into(),
                "notes".into(),
                "art".into(),
            ],
            builtin: false,
        });
        book.kit.kinds = specs;
        book.kit.tables.entry(kid.clone()).or_default();
        self.dirty = true;
        self.open_kit_kind(&kid);
        self.show_flash("Library added. Save the ruleset.");
    }

    pub fn remove_kit_kind(&mut self, kind: &str) {
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        if RulesKit::KINDS.iter().any(|(id, _)| *id == kind) {
            self.show_flash("Built-in libraries stay on the kit.");
            return;
        }
        let mut specs = book.kit.kind_specs();
        specs.retain(|spec| spec.id != kind);
        book.kit.kinds = specs;
        book.kit.tables.remove(kind);
        book.kit.faces.retain(|_, face| face.kind != kind);
        self.dirty = true;
        self.open_kit_kind("items");
        self.show_flash("Library removed.");
    }
}
