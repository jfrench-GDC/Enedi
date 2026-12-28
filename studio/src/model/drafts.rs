//! The text a person is typing, before it reaches a document.

use super::*;

impl Studio {
    pub(super) fn seed_credit_drafts(&mut self, prefix: &str, credit: &Credits) {
        for (role, value) in [
            ("designer", credit.designer.as_str()),
            ("author", credit.author.as_str()),
            ("publisher", credit.publisher.as_str()),
            ("developer", credit.developer.as_str()),
        ] {
            let key = format!("{prefix}-credit-{role}");
            self.drafts
                .entry(key)
                .and_modify(|edit| edit.text = value.to_string())
                .or_insert_with(|| TextEdit::new(value));
        }
    }

    pub(crate) fn load_fields(&mut self) {
        let (name, body) = self.fields_of();
        self.name_edit = TextEdit::new(name);
        self.body_edit = TextEdit::new(body);
        self.rule_size_edit = NumberFieldState::new(
            self.selected_rule_entry()
                .filter(|entry| matches!(entry.kind.as_str(), "track" | "clock"))
                .map(|entry| entry.details.size as f64),
        );
        let kit_face = self.drafts.get("@kit.face").map(|edit| edit.text.clone());
        let session: Vec<(String, String)> = self
            .drafts
            .iter()
            .filter(|(key, _)| key.starts_with('@'))
            .map(|(key, edit)| (key.clone(), edit.text.clone()))
            .collect();
        let pairs = self.draft_pairs();
        self.drafts.clear();
        for (key, value) in pairs {
            self.drafts.insert(key, TextEdit::new(value));
        }
        if let Some(credit) = self.open_scenario().map(|scene| scene.credit.clone()) {
            self.seed_credit_drafts("scenario", &credit);
        }
        if let Some(credit) = self.open_book_doc().map(|book| book.credit.clone()) {
            self.seed_credit_drafts("book", &credit);
        }
        if let Selection::KitEntry { kind, .. } = &self.selection {
            let editor = self
                .open_book_doc()
                .map(|book| book.kit.kind_editor(kind))
                .unwrap_or_else(|| kind.clone());
            match editor.as_str() {
                "puzzles" => self.seed_kit_puzzle_element_drafts(),
                "items" => {
                    self.seed_kit_ability_drafts();
                    self.seed_kit_effect_drafts();
                }
                "enemies" => self.seed_kit_enemy_drafts(),
                "tokens" => self.seed_kit_play_drafts(),
                _ => {}
            }
        }
        if self.kit {
            self.seed_kit_kind_spec_drafts();
        }
        if matches!(self.selection, Selection::Threat(_)) {
            self.seed_all_enemy_clock_drafts();
        }
        if let Some(face) = kit_face {
            self.draft_mut("@kit.face").text = face;
        }
        for (key, value) in session {
            self.drafts.insert(key, TextEdit::new(value));
        }
        self.seed_card_name_drafts();
    }

    pub(super) fn seed_card_name_drafts(&mut self) {
        let cards = self
            .mechanic("procedures")
            .and_then(|doc| doc.get("cards").and_then(|rows| rows.as_array()).cloned())
            .unwrap_or_default();
        for card in cards {
            let Some(id) = card.get("id").and_then(|value| value.as_str()) else {
                continue;
            };
            if id.is_empty() {
                continue;
            }
            let label = card
                .get("label")
                .and_then(|value| value.as_str())
                .filter(|text| !text.is_empty())
                .unwrap_or(id);
            let key = format!("definition-card-{id}-name");
            self.drafts
                .entry(key)
                .or_insert_with(|| TextEdit::new(label));
        }
    }

    pub(super) fn seed_all_enemy_clock_drafts(&mut self) {
        let raw = self
            .drafts
            .get("enemies")
            .map(|d| d.text.clone())
            .unwrap_or_else(|| "[]".into());
        let Ok(doc) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return;
        };
        let Some(rows) = doc.as_array() else {
            return;
        };
        for (ei, enemy) in rows.iter().enumerate() {
            let Some(clocks) = enemy.get("clocks").and_then(|v| v.as_array()) else {
                continue;
            };
            for (ci, clock) in clocks.iter().enumerate() {
                self.seed_enemy_clock_draft(ei, ci, clock);
            }
        }
    }

    pub fn seed_enemy_clock_draft(
        &mut self,
        enemy_index: usize,
        clock_index: usize,
        clock: &serde_json::Value,
    ) {
        let prefix = format!("@enemy.{enemy_index}.clock.{clock_index}");
        let when = clock.get("when").cloned().unwrap_or(serde_json::json!({}));
        self.set_draft(
            &format!("{prefix}.when_kind"),
            when.get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("stat_below"),
        );
        for key in [
            "stat", "value", "who", "status", "from", "to", "role", "n", "compare", "event",
            "ability",
        ] {
            if let Some(v) = when.get(key) {
                let text = match v {
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::String(t) => t.clone(),
                    _ => String::new(),
                };
                self.set_draft(&format!("{prefix}.when_{key}"), &text);
            }
        }
        self.set_draft(
            &format!("{prefix}.shape"),
            clock
                .get("shape")
                .and_then(|v| v.as_str())
                .unwrap_or("schedule"),
        );
        let beat = clock
            .get("on_fill")
            .cloned()
            .or_else(|| {
                clock
                    .get("beats")
                    .and_then(|v| v.as_array())
                    .and_then(|a| a.first().cloned())
            })
            .unwrap_or(serde_json::json!({}));
        self.set_draft(
            &format!("{prefix}.op"),
            beat.get("op")
                .or_else(|| beat.get("do"))
                .and_then(|v| v.as_str())
                .unwrap_or("climate"),
        );
        for key in [
            "climate",
            "encounter",
            "status",
            "event",
            "ability",
            "text",
            "stinger",
            "rounds",
        ] {
            let text = match beat.get(key) {
                Some(serde_json::Value::Number(n)) => n.to_string(),
                Some(serde_json::Value::String(t)) => t.clone(),
                _ => String::new(),
            };
            self.set_draft(&format!("{prefix}.{key}"), &text);
        }
    }

    /// Fold `@enemy.*.clock.*` inspector drafts into the enemies JSON draft before save.
    pub(super) fn apply_enemy_clock_drafts_to_enemies(&mut self) {
        let raw = self
            .drafts
            .get("enemies")
            .map(|d| d.text.clone())
            .unwrap_or_else(|| "[]".into());
        let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return;
        };
        let enemy_count = doc.as_array().map(|rows| rows.len()).unwrap_or(0);
        let mut jobs: Vec<(usize, usize, String, Vec<String>)> = Vec::new();
        for ei in 0..enemy_count {
            let clocks_len = doc
                .get(ei)
                .and_then(|enemy| enemy.get("clocks"))
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            for ci in 0..clocks_len {
                let prefix = format!("@enemy.{ei}.clock.{ci}");
                let when_kind = self
                    .drafts
                    .get(&format!("{prefix}.when_kind"))
                    .map(|d| d.text.clone())
                    .unwrap_or_default();
                if when_kind.is_empty() {
                    continue;
                }
                let params = self.world_trigger_params(&when_kind);
                jobs.push((ei, ci, when_kind, params));
            }
        }
        for (ei, ci, when_kind, params) in jobs {
            let prefix = format!("@enemy.{ei}.clock.{ci}");
            let mut values = std::collections::HashMap::<String, String>::new();
            for key in [
                "shape",
                "op",
                "climate",
                "encounter",
                "status",
                "event",
                "ability",
                "text",
                "stinger",
                "rounds",
            ] {
                if let Some(edit) = self.drafts.get(&format!("{prefix}.{key}")) {
                    values.insert(key.into(), edit.text.clone());
                }
            }
            for param in &params {
                if let Some(edit) = self.drafts.get(&format!("{prefix}.when_{param}")) {
                    values.insert(format!("when_{param}"), edit.text.clone());
                }
            }
            let Some(clock) = doc
                .pointer_mut(&format!("/{ei}/clocks/{ci}"))
                .and_then(|v| v.as_object_mut())
            else {
                continue;
            };
            let mut when = serde_json::Map::new();
            when.insert("kind".into(), serde_json::Value::String(when_kind));
            for param in params {
                let value = values
                    .get(&format!("when_{param}"))
                    .cloned()
                    .unwrap_or_default();
                if value.is_empty() {
                    continue;
                }
                if matches!(param.as_str(), "value" | "n") {
                    if let Ok(n) = value.parse::<i64>() {
                        when.insert(param, serde_json::json!(n));
                        continue;
                    }
                }
                when.insert(param, serde_json::Value::String(value));
            }
            clock.insert("when".into(), serde_json::Value::Object(when));
            let shape = values.get("shape").cloned().unwrap_or_default();
            if !shape.is_empty() {
                clock.insert("shape".into(), serde_json::Value::String(shape.clone()));
            }
            let op = values.get("op").cloned().unwrap_or_default();
            let mut beat = serde_json::Map::new();
            beat.insert("after".into(), serde_json::json!(1));
            if !op.is_empty() {
                beat.insert("op".into(), serde_json::Value::String(op));
            }
            for key in [
                "climate",
                "encounter",
                "status",
                "event",
                "ability",
                "text",
                "stinger",
            ] {
                if let Some(value) = values.get(key).filter(|v| !v.is_empty()) {
                    beat.insert(key.into(), serde_json::Value::String(value.clone()));
                }
            }
            if let Some(rounds) = values.get("rounds") {
                if let Ok(n) = rounds.parse::<i64>() {
                    beat.insert("rounds".into(), serde_json::json!(n));
                }
            }
            if shape == "progress" {
                clock.insert("on_fill".into(), serde_json::Value::Object(beat));
                clock.remove("beats");
            } else {
                clock.insert(
                    "beats".into(),
                    serde_json::json!([serde_json::Value::Object(beat)]),
                );
                clock.remove("on_fill");
            }
        }
        // Fold into the draft only. The caller is `commit_selection`; committing from here
        // would call back into this function without end.
        self.drafts
            .insert("enemies".into(), TextEdit::new(&doc.to_string()));
    }

    pub(super) fn seed_kit_kind_spec_drafts(&mut self) {
        let kind = self.kit_kind.clone();
        let Some(book) = self.open_book_doc() else {
            return;
        };
        let custom = book
            .kit
            .kind_specs()
            .into_iter()
            .find(|spec| spec.id == kind && !spec.builtin);
        let Some(spec) = custom else {
            self.drafts.remove("_kind.label");
            self.drafts.remove("_kind.fields");
            return;
        };
        let fields = spec.fields.join(", ");
        self.drafts
            .insert("_kind.label".into(), TextEdit::new(&spec.label));
        self.drafts
            .insert("_kind.fields".into(), TextEdit::new(&fields));
    }

    pub fn commit_kit_kind_spec(&mut self) {
        let kind = self.kit_kind.clone();
        let label = self
            .drafts
            .get("_kind.label")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let fields_raw = self
            .drafts
            .get("_kind.fields")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let fields = parse_kind_fields_list(&fields_raw);
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        let mut specs = book.kit.kind_specs();
        let Some(spec) = specs
            .iter_mut()
            .find(|spec| spec.id == kind && !spec.builtin)
        else {
            return;
        };
        let title = if label.trim().is_empty() {
            kind.replace('-', " ")
        } else {
            label.trim().to_string()
        };
        spec.label = title;
        spec.fields = fields;
        book.kit.kinds = specs;
        self.dirty = true;
    }

    pub fn draft_mut(&mut self, key: &str) -> &mut TextEdit {
        self.drafts
            .entry(key.to_string())
            .or_insert_with(|| TextEdit::new(""))
    }

    pub fn set_draft(&mut self, key: &str, value: &str) {
        self.drafts.insert(key.to_string(), TextEdit::new(value));
        self.commit_selection();
    }
}
