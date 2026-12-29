//! The settings beside a rules page.

use super::*;

impl Studio {
    pub(super) fn seed_rules_rail(&mut self) {
        if let Some(name) = self.open_book_doc().map(|book| book.name.clone()) {
            self.drafts
                .entry("book-name".into())
                .and_modify(|edit| edit.text = name.clone())
                .or_insert_with(|| TextEdit::new(&name));
        }
        if let Some(credit) = self.open_book_doc().map(|book| book.credit.clone()) {
            self.seed_credit_drafts("book", &credit);
        }
        self.rules_rail_drafts = self
            .open_book_doc()
            .map(|book| {
                book.screens
                    .rail
                    .iter()
                    .map(|tab| (tab.id.clone(), TextEdit::new(&tab.label)))
                    .collect()
            })
            .unwrap_or_default();
        self.rules_value_drafts = self
            .open_book_doc()
            .map(|book| {
                let mut drafts: HashMap<(bool, String), TextEdit> = book
                    .mechanics
                    .iter()
                    .map(|(key, value)| {
                        let text = value.as_str().map(str::to_owned).unwrap_or_else(|| {
                            serde_json::to_string_pretty(value)
                                .unwrap_or_else(|_| value.to_string())
                        });
                        ((false, key.clone()), TextEdit::new(&text))
                    })
                    .chain(
                        book.wait_lines
                            .iter()
                            .map(|(key, value)| ((true, key.clone()), TextEdit::new(value))),
                    )
                    .collect();
                // Flatten die_kinds.* so Table Designer → Dice can edit colour/type fields.
                if let Some(kinds) = book
                    .mechanics
                    .get("die_kinds")
                    .and_then(|value| value.as_object())
                {
                    for (kind, spec) in kinds {
                        let Some(fields) = spec.as_object() else {
                            continue;
                        };
                        for (field, value) in fields {
                            let text = value
                                .as_str()
                                .map(str::to_owned)
                                .unwrap_or_else(|| value.to_string());
                            drafts.insert(
                                (false, format!("die_kinds.{kind}.{field}")),
                                TextEdit::new(&text),
                            );
                        }
                    }
                }
                drafts
            })
            .unwrap_or_default();
        self.seed_label_drafts();
    }

    /// Choose a die kind's engraving. Saved with the book like any other die look.
    pub fn set_die_kind_pattern(&mut self, kind: &str, pattern: crate::dice::Pattern) {
        self.rules_value_drafts.insert(
            (false, format!("die_kinds.{kind}.pattern")),
            TextEdit::new(pattern.key()),
        );
        self.write_die_kind_field(kind, "pattern");
    }

    pub fn write_die_kind_field(&mut self, kind: &str, field: &str) {
        let key = format!("die_kinds.{kind}.{field}");
        let Some(text) = self
            .rules_value_drafts
            .get(&(false, key))
            .map(|draft| draft.text.trim().to_string())
        else {
            return;
        };
        let next = match field {
            "sides" | "count" | "rim_width" => match text.parse::<i64>() {
                Ok(n) if n > 0 => serde_json::Value::from(n),
                _ => return,
            },
            "keep" => {
                let keep = text.to_lowercase();
                if !matches!(keep.as_str(), "all" | "highest" | "lowest") {
                    return;
                }
                serde_json::Value::from(keep)
            }
            "fill" | "rim" | "ink" => {
                if !(text.starts_with('#') && (text.len() == 7 || text.len() == 9)) {
                    return;
                }
                serde_json::Value::from(text)
            }
            "pattern" => {
                // A pattern is one of the engravings the renderer knows, stored by key.
                let known = crate::dice::Pattern::ALL
                    .iter()
                    .find(|pattern| pattern.key() == text.to_lowercase());
                match known {
                    Some(pattern) => serde_json::Value::from(pattern.key()),
                    None => return,
                }
            }
            "label" => {
                if text.is_empty() || text.chars().count() > 40 {
                    return;
                }
                serde_json::Value::from(text)
            }
            _ => serde_json::Value::from(text),
        };
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let kinds = book
            .mechanics
            .entry("die_kinds".into())
            .or_insert_with(|| serde_json::json!({}));
        let Some(map) = kinds.as_object_mut() else {
            return;
        };
        let row = map
            .entry(kind.to_string())
            .or_insert_with(|| serde_json::json!({}));
        let Some(fields) = row.as_object_mut() else {
            return;
        };
        fields.insert(field.to_string(), next);
        let synced = kinds.clone();
        if let Some(draft) = self
            .rules_value_drafts
            .get_mut(&(false, "die_kinds".into()))
        {
            draft.text = synced.to_string();
        }
        self.dirty = true;
    }

    pub fn edit_rules_value(&mut self, wait: bool, key: &str) -> &mut TextEdit {
        self.rules_value_drafts
            .entry((wait, key.to_string()))
            .or_insert_with(|| TextEdit::new(""))
    }

    pub(super) fn rules_with_drafts(&self, book: &Book) -> Result<Book, String> {
        let mut book = book.clone();
        for ((wait, key), draft) in &self.rules_value_drafts {
            let text = draft.text.trim();
            if *wait {
                if text.is_empty() || text.chars().count() > 160 {
                    return Err(format!("Wait line {key} must contain 1–160 characters."));
                }
                book.wait_lines.insert(key.clone(), text.to_string());
            } else if let Some(value) = book.mechanics.get_mut(key) {
                if value.is_string() {
                    *value = text.into();
                } else {
                    let next: serde_json::Value = serde_json::from_str(text)
                        .map_err(|_| format!("Enter valid JSON for {key}."))?;
                    if std::mem::discriminant(value) != std::mem::discriminant(&next)
                        || (value.is_i64() && !next.is_i64())
                    {
                        return Err(format!("Keep the same value type for {key}."));
                    }
                    if matches!(
                        key.as_str(),
                        "reactions" | "improvised" | "sanity" | "conditions"
                    ) {
                        if let Some(flag) = next.as_bool() {
                            book.flags.insert(key.clone(), flag);
                        }
                    }
                    if key == "hand_slots" {
                        if let Some(slots) = next.as_i64() {
                            book.flags.insert("hands".into(), slots > 0);
                        }
                    }
                    *value = next;
                }
            }
        }
        Ok(book)
    }

    pub fn edit_rules_rail(&mut self, id: &str) -> &mut TextEdit {
        self.rules_rail_drafts
            .entry(id.to_owned())
            .or_insert_with(|| TextEdit::new(""))
    }

    pub fn write_rules_rail(&mut self, id: &str) {
        let Some(label) = self
            .rules_rail_drafts
            .get(id)
            .map(|draft| draft.text.clone())
        else {
            return;
        };
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if let Some(tab) = book.screens.rail.iter_mut().find(|tab| tab.id == id) {
            tab.label = label;
            self.dirty = true;
        }
    }

    pub fn set_rules_rail_icon(&mut self, id: &str, icon: String) {
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if let Some(tab) = book.screens.rail.iter_mut().find(|tab| tab.id == id) {
            tab.icon = icon;
            self.dirty = true;
        }
    }

    pub fn add_rules_rail_tab(&mut self) {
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
                "tab".to_string()
            } else {
                format!("tab-{n}")
            };
            if !book.screens.rail.iter().any(|tab| tab.id == candidate) {
                break candidate;
            }
            n += 1;
            if n > 64 {
                self.status = "Too many custom tabs.".into();
                return;
            }
        };
        let label = "New tab".to_string();
        book.screens.rail.push(RailTab {
            id: id.clone(),
            label: label.clone(),
            icon: String::new(),
        });
        if !book.screens.player.iter().any(|zone| zone.id == id) {
            book.screens.player.push(ScreenZone {
                id: id.clone(),
                title: label,
                blocks: Vec::new(),
            });
        }
        self.dirty = true;
        self.seed_rules_rail();
        self.show_flash("Tab added.");
    }

    pub fn remove_rules_rail_tab(&mut self, id: &str) {
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if book.screens.rail.len() <= 1 {
            self.show_flash("Keep at least one player tab.");
            return;
        }
        if !book.screens.rail.iter().any(|tab| tab.id == id) {
            return;
        }
        book.screens.rail.retain(|tab| tab.id != id);
        let zone_id = if id == "you" { "hero" } else { id };
        // Only drop custom zones; built-in pages stay available for Table Designer.
        if !matches!(id, "play" | "you" | "pack" | "journal" | "hands") {
            book.screens.player.retain(|zone| zone.id != zone_id);
        }
        if self.designer.tab == id || self.designer.tab == zone_id {
            self.designer.tab = book
                .screens
                .rail
                .first()
                .map(|tab| tab.id.clone())
                .unwrap_or_else(|| "play".into());
        }
        self.dirty = true;
        self.seed_rules_rail();
        self.show_flash("Tab removed.");
    }

    pub fn toggle_rules_flag(&mut self, key: &str) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let next = {
            let Some(book) = self
                .books
                .iter_mut()
                .find(|book| Some(&book.id) == self.book.as_ref())
            else {
                return;
            };
            let Some(flag) = book.flags.get_mut(key) else {
                return;
            };
            *flag = !*flag;
            let next = *flag;
            if matches!(key, "reactions" | "improvised" | "sanity" | "conditions") {
                if let Some(value) = book.mechanics.get_mut(key) {
                    *value = serde_json::Value::Bool(next);
                } else {
                    book.mechanics
                        .insert(key.to_string(), serde_json::Value::Bool(next));
                }
            }
            // Hands is rebuilt from hand_slots on reload — keep slots in sync when present.
            if key == "hands" && book.mechanics.contains_key("hand_slots") {
                let slots = if next {
                    book.mechanics
                        .get("hand_slots")
                        .and_then(|value| value.as_i64())
                        .filter(|n| *n > 0)
                        .unwrap_or(2)
                } else {
                    0
                };
                book.mechanics
                    .insert("hand_slots".into(), serde_json::Value::from(slots));
            }
            next
        };
        if matches!(key, "reactions" | "improvised" | "sanity" | "conditions") {
            if let Some(draft) = self.rules_value_drafts.get_mut(&(false, key.to_string())) {
                draft.text = if next { "true".into() } else { "false".into() };
            }
        }
        if key == "hands" {
            if let Some(slots) = self
                .open_book_doc()
                .and_then(|book| book.mechanics.get("hand_slots"))
                .and_then(|value| value.as_i64())
            {
                if let Some(draft) = self
                    .rules_value_drafts
                    .get_mut(&(false, "hand_slots".to_string()))
                {
                    draft.text = slots.to_string();
                }
            }
        }
        self.dirty = true;
    }

    /// Seed default die_kinds chrome when a book has none (Dicebound defaults).
    pub fn seed_die_kinds(&mut self) {
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if book
            .mechanics
            .get("die_kinds")
            .and_then(|value| value.as_object())
            .is_some_and(|map| !map.is_empty())
        {
            return;
        }
        let kinds = serde_json::json!({
            "player": {
                "label": "Action Die", "sides": 20, "count": 1, "keep": "all",
                "fill": "#c4922e", "rim": "#6d4c14", "ink": "#1a1206",
                "rim_width": 2, "pattern": "gold"
            },
            "enemy": {
                "label": "Enemy Die", "sides": 20, "count": 1, "keep": "all",
                "fill": "#121218", "rim": "#a0121c", "ink": "#f0c8c4",
                "rim_width": 3, "pattern": "obsidian"
            },
            "boss": {
                "label": "Boss Die", "sides": 20, "count": 2, "keep": "highest",
                "fill": "#0c0c10", "rim": "#C6A15A", "ink": "#f6e2a8",
                "rim_width": 4, "pattern": "obsidian"
            },
            "omen": {
                "label": "Red Die", "sides": 20, "count": 1, "keep": "all",
                "fill": "#c23a2e", "rim": "#5a1210", "ink": "#2a0c0a",
                "rim_width": 2, "pattern": "blood"
            },
            "pool": {
                "label": "Pool Die", "sides": 4, "count": 1, "keep": "all",
                "fill": "#E8DCC8", "rim": "#1B2838", "ink": "#1B2838",
                "rim_width": 2, "pattern": "bone"
            }
        });
        book.mechanics.insert("die_kinds".into(), kinds);
        self.dirty = true;
        self.seed_rules_rail();
        self.show_flash("Die looks added. Save to keep them.");
    }
}
