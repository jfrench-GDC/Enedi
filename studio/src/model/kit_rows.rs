//! The rows inside a kit entry: abilities, plays, attacks, and puzzle parts.

use super::*;

impl Studio {
    /// Append an interactive step on the open puzzle template.
    pub fn add_kit_puzzle_element(&mut self) {
        let mut elements = self.kit_puzzle_elements();
        let n = elements.len() + 1;
        elements.push(serde_json::json!({
            "id": format!("step-{n}"),
            "label": format!("Step {n}"),
            "kind": "action",
            "detail": "",
            "on_success": "",
            "on_fail": "",
        }));
        self.write_kit_puzzle_elements(elements);
        self.seed_kit_puzzle_element_drafts();
        self.show_flash("Puzzle step added.");
    }

    pub fn remove_kit_puzzle_element(&mut self, index: usize) {
        let mut elements = self.kit_puzzle_elements();
        if index >= elements.len() {
            return;
        }
        elements.remove(index);
        self.write_kit_puzzle_elements(elements);
        self.seed_kit_puzzle_element_drafts();
        self.show_flash("Puzzle step removed.");
    }

    pub fn set_kit_puzzle_element_field(&mut self, index: usize, field: &str, value: &str) {
        let mut elements = self.kit_puzzle_elements();
        let Some(entry) = elements.get_mut(index).and_then(|row| row.as_object_mut()) else {
            return;
        };
        let trimmed = value.trim();
        if field == "kind" {
            let kind = match trimmed {
                "check" | "item" | "speak" | "examine" => trimmed,
                _ => "action",
            };
            entry.insert("kind".into(), kind.into());
        } else if matches!(field, "label" | "detail" | "on_success" | "on_fail" | "id") {
            entry.insert(field.into(), trimmed.into());
        } else {
            return;
        }
        // Keep pe.* TextEdits intact so typing does not lose focus mid-edit.
        self.write_kit_puzzle_elements(elements);
    }

    pub(super) fn kit_puzzle_elements(&self) -> Vec<serde_json::Value> {
        let raw = self
            .drafts
            .get("elements")
            .map(|edit| edit.text.as_str())
            .unwrap_or("[]");
        match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(serde_json::Value::Array(rows)) => rows,
            _ => Vec::new(),
        }
    }

    pub(super) fn write_kit_puzzle_elements(&mut self, elements: Vec<serde_json::Value>) {
        let text = serde_json::to_string_pretty(&serde_json::Value::Array(elements))
            .unwrap_or_else(|_| "[]".into());
        self.drafts.insert("elements".into(), TextEdit::new(&text));
        self.commit_selection();
    }

    pub(super) fn seed_kit_puzzle_element_drafts(&mut self) {
        self.drafts.retain(|key, _| !key.starts_with("pe."));
        for (index, row) in self.kit_puzzle_elements().into_iter().enumerate() {
            let obj = row.as_object();
            for field in ["label", "detail", "on_success", "on_fail"] {
                let value = obj
                    .and_then(|map| map.get(field))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                self.drafts
                    .insert(format!("pe.{index}.{field}"), TextEdit::new(value));
            }
        }
    }

    /// Append a card ability (cost / check / effects).
    pub fn add_kit_ability(&mut self) {
        let mut abilities = self.kit_abilities();
        let n = abilities.len() + 1;
        let open = self.book.clone();
        let cost = self.first_attribute(|book| Some(&book.id) == open.as_ref());
        if self
            .open_book_doc()
            .is_some_and(|book| book.older_family() == "storyteller")
        {
            abilities.push(serde_json::json!({
                "name": format!("ability_{n}"),
                "check": {"ability": "Strength+Brawl"},
            }));
        } else {
            abilities.push(serde_json::json!({
                "name": format!("ability_{n}"),
                "cost": cost,
                "effect": {"damage": "1d4"},
            }));
        }
        self.write_kit_abilities(abilities);
        self.seed_kit_ability_drafts();
        self.show_flash("Ability added.");
    }

    pub fn remove_kit_ability(&mut self, index: usize) {
        let mut abilities = self.kit_abilities();
        if index >= abilities.len() {
            return;
        }
        abilities.remove(index);
        self.write_kit_abilities(abilities);
        self.seed_kit_ability_drafts();
        self.show_flash("Ability removed.");
    }

    pub fn set_kit_ability_field(&mut self, index: usize, field: &str, value: &str) {
        let mut abilities = self.kit_abilities();
        let Some(entry) = abilities.get_mut(index).and_then(|row| row.as_object_mut()) else {
            return;
        };
        let trimmed = value.trim();
        match field {
            "name" => {
                entry.insert("name".into(), trimmed.into());
            }
            "label" => {
                if trimmed.is_empty() {
                    entry.remove("label");
                } else {
                    entry.insert("label".into(), trimmed.into());
                }
            }
            "cost" => {
                let cost = parse_tag_map(trimmed);
                if cost.is_empty() {
                    entry.remove("cost");
                } else {
                    entry.insert("cost".into(), serde_json::Value::Object(cost));
                }
            }
            "check_ability" | "check_dc" | "check_partial" | "check_tag" => {
                let mut check = entry
                    .get("check")
                    .and_then(|v| v.as_object())
                    .cloned()
                    .unwrap_or_default();
                let key = field.trim_start_matches("check_");
                if trimmed.is_empty() {
                    check.remove(key);
                } else if key == "dc" || key == "partial" {
                    if let Ok(n) = trimmed.parse::<i64>() {
                        check.insert(key.into(), n.into());
                    }
                } else {
                    check.insert(key.into(), trimmed.into());
                }
                let empty = check
                    .get("ability")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .is_empty()
                    && check.get("dc").is_none();
                if empty {
                    entry.remove("check");
                } else {
                    entry.insert("check".into(), serde_json::Value::Object(check));
                }
            }
            "damage" | "status" | "status_rounds" | "sanity" | "heal" | "journal" | "condition" => {
                patch_effect_field(entry, "effect", field, trimmed);
            }
            "partial_damage" | "partial_status" | "partial_journal" => {
                let key = field.trim_start_matches("partial_");
                patch_effect_field(entry, "partial_effect", key, trimmed);
            }
            "fail_damage" | "fail_status" | "fail_journal" | "fail_sanity" => {
                let key = field.trim_start_matches("fail_");
                patch_effect_field(entry, "fail_effect", key, trimmed);
            }
            "grant" | "learn" => {
                patch_effect_list_field(entry, "effect", field, trimmed);
            }
            "extra_effect" => {
                if trimmed.is_empty() {
                    // leave structured keys; clear only freeform extras later
                } else if let Ok(serde_json::Value::Object(extra)) =
                    serde_json::from_str::<serde_json::Value>(trimmed)
                {
                    let mut effect = entry
                        .get("effect")
                        .and_then(|v| v.as_object())
                        .cloned()
                        .unwrap_or_default();
                    for (key, value) in extra {
                        if KIT_EFFECT_SCALAR_KEYS.contains(&key.as_str())
                            || KIT_EFFECT_EXTRA_KEYS.contains(&key.as_str())
                        {
                            continue;
                        }
                        effect.insert(key, value);
                    }
                    entry.insert("effect".into(), serde_json::Value::Object(effect));
                }
            }
            _ => return,
        }
        self.write_kit_abilities(abilities);
    }

    pub(crate) fn kit_abilities(&self) -> Vec<serde_json::Value> {
        let raw = self
            .drafts
            .get("abilities")
            .map(|edit| edit.text.as_str())
            .unwrap_or("[]");
        match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(serde_json::Value::Array(rows)) => rows,
            _ => Vec::new(),
        }
    }

    pub(super) fn write_kit_abilities(&mut self, abilities: Vec<serde_json::Value>) {
        let text = serde_json::to_string_pretty(&serde_json::Value::Array(abilities))
            .unwrap_or_else(|_| "[]".into());
        self.drafts.insert("abilities".into(), TextEdit::new(&text));
        self.commit_selection();
    }

    pub(super) fn seed_kit_ability_drafts(&mut self) {
        self.drafts.retain(|key, _| !key.starts_with("ab."));
        for (index, row) in self.kit_abilities().into_iter().enumerate() {
            let obj = row.as_object();
            let name = obj
                .and_then(|m| m.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            self.drafts
                .insert(format!("ab.{index}.name"), TextEdit::new(name));
            let label = obj
                .and_then(|m| m.get("label"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            self.drafts
                .insert(format!("ab.{index}.label"), TextEdit::new(label));
            let cost = obj
                .and_then(|m| m.get("cost"))
                .map(format_tag_map)
                .unwrap_or_default();
            self.drafts
                .insert(format!("ab.{index}.cost"), TextEdit::new(&cost));
            let check = obj.and_then(|m| m.get("check")).and_then(|v| v.as_object());
            self.drafts.insert(
                format!("ab.{index}.check_ability"),
                TextEdit::new(
                    check
                        .and_then(|m| m.get("ability"))
                        .and_then(|v| v.as_str())
                        .unwrap_or(""),
                ),
            );
            self.drafts.insert(
                format!("ab.{index}.check_dc"),
                TextEdit::new(
                    check
                        .and_then(|m| m.get("dc"))
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                ),
            );
            self.drafts.insert(
                format!("ab.{index}.check_partial"),
                TextEdit::new(
                    check
                        .and_then(|m| m.get("partial"))
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                ),
            );
            self.drafts.insert(
                format!("ab.{index}.check_tag"),
                TextEdit::new(
                    check
                        .and_then(|m| m.get("tag"))
                        .and_then(|v| v.as_str())
                        .unwrap_or(""),
                ),
            );
            let effect = obj
                .and_then(|m| m.get("effect"))
                .and_then(|v| v.as_object());
            for field in KIT_EFFECT_SCALAR_KEYS {
                let value = effect
                    .and_then(|m| m.get(*field))
                    .map(|v| match v {
                        serde_json::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                self.drafts
                    .insert(format!("ab.{index}.{field}"), TextEdit::new(&value));
            }
            for field in KIT_EFFECT_EXTRA_KEYS {
                let value = effect
                    .and_then(|m| m.get(*field))
                    .map(format_id_list)
                    .unwrap_or_default();
                self.drafts
                    .insert(format!("ab.{index}.{field}"), TextEdit::new(&value));
            }
            let mut extras = serde_json::Map::new();
            if let Some(effect) = effect {
                for (key, value) in effect {
                    if KIT_EFFECT_SCALAR_KEYS.contains(&key.as_str())
                        || KIT_EFFECT_EXTRA_KEYS.contains(&key.as_str())
                    {
                        continue;
                    }
                    extras.insert(key.clone(), value.clone());
                }
            }
            let extra_text = if extras.is_empty() {
                String::new()
            } else {
                serde_json::to_string_pretty(&serde_json::Value::Object(extras)).unwrap_or_default()
            };
            self.drafts.insert(
                format!("ab.{index}.extra_effect"),
                TextEdit::new(&extra_text),
            );
            let partial = obj
                .and_then(|m| m.get("partial_effect"))
                .and_then(|v| v.as_object());
            for field in ["damage", "status", "journal"] {
                let value = partial
                    .and_then(|m| m.get(field))
                    .map(|v| match v {
                        serde_json::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                self.drafts
                    .insert(format!("ab.{index}.partial_{field}"), TextEdit::new(&value));
            }
            let fail = obj
                .and_then(|m| m.get("fail_effect"))
                .and_then(|v| v.as_object());
            for field in ["damage", "status", "journal", "sanity"] {
                let value = fail
                    .and_then(|m| m.get(field))
                    .map(|v| match v {
                        serde_json::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                self.drafts
                    .insert(format!("ab.{index}.fail_{field}"), TextEdit::new(&value));
            }
        }
    }

    pub(crate) fn kit_plays(&self) -> Vec<serde_json::Value> {
        let raw = self
            .drafts
            .get("plays")
            .map(|edit| edit.text.as_str())
            .unwrap_or("[]");
        match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(serde_json::Value::Array(rows)) => rows,
            _ => Vec::new(),
        }
    }

    pub(super) fn write_kit_plays(&mut self, rows: Vec<serde_json::Value>) {
        let text = if rows.is_empty() {
            String::new()
        } else {
            serde_json::to_string_pretty(&serde_json::Value::Array(rows)).unwrap_or_default()
        };
        self.drafts.insert("plays".into(), TextEdit::new(&text));
        self.commit_selection();
    }

    /// A token's plays as one draft per field (`pl.0.name`, `pl.0.cost`, `pl.0.effect`).
    pub fn seed_kit_play_drafts(&mut self) {
        self.drafts.retain(|key, _| !key.starts_with("pl."));
        for (index, row) in self.kit_plays().into_iter().enumerate() {
            for field in ["name", "cost", "effect", "target"] {
                if matches!(field, "cost" | "effect")
                    && row.get(field).is_some_and(|value| value.is_object())
                {
                    continue;
                }
                let value = row
                    .get(field)
                    .and_then(|value| value.as_str())
                    .or_else(|| {
                        (field == "target")
                            .then(|| row.pointer("/effect/target"))
                            .flatten()
                            .and_then(|value| value.as_str())
                    })
                    .unwrap_or("");
                self.drafts
                    .insert(format!("pl.{index}.{field}"), TextEdit::new(value));
            }
        }
    }

    pub fn add_kit_play(&mut self) {
        let mut rows = self.kit_plays();
        let row = if self.blank_authoring() {
            serde_json::json!({"name": format!("Play {}", rows.len() + 1)})
        } else {
            serde_json::json!({"name": format!("Play {}", rows.len() + 1), "cost": "", "effect": ""})
        };
        rows.push(row);
        self.write_kit_plays(rows);
        self.seed_kit_play_drafts();
    }

    pub fn remove_kit_play(&mut self, index: usize) {
        let mut rows = self.kit_plays();
        if index < rows.len() {
            rows.remove(index);
            self.write_kit_plays(rows);
            self.seed_kit_play_drafts();
        }
    }

    pub fn kit_play_is_versioned(&self, index: usize) -> bool {
        self.kit_plays()
            .get(index)
            .and_then(|row| row.pointer("/effect/operation"))
            .is_some()
    }

    pub fn set_kit_play_spend(&mut self, index: usize, resource: &str, amount: i64) {
        if !self.blank_authoring() || resource.is_empty() || amount <= 0 {
            return;
        }
        let mut rows = self.kit_plays();
        let Some(obj) = rows.get_mut(index).and_then(|row| row.as_object_mut()) else {
            return;
        };
        obj.insert(
            "cost".into(),
            serde_json::json!({"resource": resource, "amount": amount}),
        );
        self.write_kit_plays(rows);
    }

    pub fn set_kit_play_operation(&mut self, index: usize, operation: &str) {
        if !self.blank_authoring()
            || !crate::procedure_ui::catalogued_operations().contains(&operation)
        {
            return;
        }
        let mut rows = self.kit_plays();
        let Some(obj) = rows.get_mut(index).and_then(|row| row.as_object_mut()) else {
            return;
        };
        let target = obj
            .get("target")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let amount = obj
            .get("effect")
            .and_then(|effect| effect.get("amount"))
            .and_then(|value| value.as_i64())
            .unwrap_or(0);
        obj.insert(
            "effect".into(),
            serde_json::json!({"operation": operation, "target": target, "amount": amount}),
        );
        self.write_kit_plays(rows);
    }

    pub fn set_kit_play_field(&mut self, index: usize, field: &str, value: &str) {
        if !matches!(field, "name" | "cost" | "effect" | "target") {
            return;
        }
        if self.blank_authoring() && matches!(field, "cost" | "effect") {
            self.status = "A blank ruleset stores a resource and an operation, not prose.".into();
            return;
        }
        let mut rows = self.kit_plays();
        let Some(obj) = rows.get_mut(index).and_then(|row| row.as_object_mut()) else {
            return;
        };
        let text = value.trim();
        if field == "target" {
            obj.insert("target".into(), text.into());
            if let Some(effect) = obj
                .get_mut("effect")
                .and_then(|effect| effect.as_object_mut())
            {
                if effect.contains_key("operation") {
                    effect.insert("target".into(), text.into());
                }
            }
        } else if obj.get(field).is_some_and(|current| current.is_object()) {
            return;
        } else {
            obj.insert(field.into(), text.into());
        }
        self.write_kit_plays(rows);
    }

    /// The pickup effect of an item as one draft per field (`fx.damage`, `fx.heal`, ...).
    pub(super) fn seed_kit_effect_drafts(&mut self) {
        self.drafts.retain(|key, _| !key.starts_with("fx."));
        let effect = self
            .drafts
            .get("effect")
            .and_then(|edit| serde_json::from_str::<serde_json::Value>(&edit.text).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        for field in KIT_EFFECT_SCALAR_KEYS {
            let value = effect
                .get(*field)
                .map(|v| match v {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .unwrap_or_default();
            self.drafts
                .insert(format!("fx.{field}"), TextEdit::new(&value));
        }
        for field in KIT_EFFECT_EXTRA_KEYS {
            let value = effect.get(*field).map(format_id_list).unwrap_or_default();
            self.drafts
                .insert(format!("fx.{field}"), TextEdit::new(&value));
        }
    }

    /// Set one field of the open item's pickup effect.
    pub fn set_kit_effect_field(&mut self, field: &str, value: &str) {
        let effect = self
            .drafts
            .get("effect")
            .and_then(|edit| serde_json::from_str::<serde_json::Value>(&edit.text).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        let mut holder = serde_json::Map::new();
        holder.insert("effect".into(), serde_json::Value::Object(effect));
        let trimmed = value.trim();
        match field {
            "grant" | "learn" => patch_effect_list_field(&mut holder, "effect", field, trimmed),
            f if KIT_EFFECT_SCALAR_KEYS.contains(&f) => {
                patch_effect_field(&mut holder, "effect", field, trimmed)
            }
            _ => return,
        }
        let text = holder
            .get("effect")
            .map(|v| serde_json::to_string_pretty(v).unwrap_or_default())
            .unwrap_or_default();
        self.drafts.insert("effect".into(), TextEdit::new(&text));
        self.commit_selection();
    }

    pub fn set_kit_tag_map_field(&mut self, field: &str, value: &str) {
        if !matches!(field, "resist" | "vuln") {
            return;
        }
        let map = parse_tag_map(value.trim());
        let text = if map.is_empty() {
            String::new()
        } else {
            serde_json::to_string_pretty(&serde_json::Value::Object(map)).unwrap_or_default()
        };
        self.drafts.insert(field.into(), TextEdit::new(&text));
        self.commit_selection();
    }

    pub fn add_kit_attack_row(&mut self) {
        let mut rows = self.kit_attack_table();
        rows.push(serde_json::json!({
            "band": "2-12",
            "name": "Strike",
            "damage": "1d6",
            "line": "",
        }));
        self.write_kit_attack_table(rows);
        self.seed_kit_enemy_drafts();
        self.show_flash("Attack band added.");
    }

    pub fn remove_kit_attack_row(&mut self, index: usize) {
        let mut rows = self.kit_attack_table();
        if index >= rows.len() {
            return;
        }
        rows.remove(index);
        self.write_kit_attack_table(rows);
        self.seed_kit_enemy_drafts();
    }

    pub fn set_kit_attack_field(&mut self, index: usize, field: &str, value: &str) {
        let mut rows = self.kit_attack_table();
        let Some(entry) = rows.get_mut(index).and_then(|row| row.as_object_mut()) else {
            return;
        };
        let trimmed = value.trim();
        match field {
            "band" | "name" | "damage" | "line" => {
                entry.insert(field.into(), trimmed.into());
            }
            "sanity" => {
                if trimmed.is_empty() {
                    entry.remove("sanity");
                } else if let Ok(n) = trimmed.parse::<i64>() {
                    entry.insert("sanity".into(), n.into());
                }
            }
            _ => return,
        }
        self.write_kit_attack_table(rows);
    }

    pub(super) fn kit_attack_table(&self) -> Vec<serde_json::Value> {
        let raw = self
            .drafts
            .get("attack_table")
            .map(|edit| edit.text.as_str())
            .unwrap_or("[]");
        match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(serde_json::Value::Array(rows)) => rows,
            _ => Vec::new(),
        }
    }

    pub(super) fn write_kit_attack_table(&mut self, rows: Vec<serde_json::Value>) {
        let text = if rows.is_empty() {
            String::new()
        } else {
            serde_json::to_string_pretty(&serde_json::Value::Array(rows))
                .unwrap_or_else(|_| "[]".into())
        };
        self.drafts
            .insert("attack_table".into(), TextEdit::new(&text));
        self.commit_selection();
    }

    pub fn add_kit_weak_point(&mut self) {
        let mut rows = self.kit_weak_points();
        let n = rows.len() + 1;
        rows.push(serde_json::json!({
            "id": format!("mark-{n}"),
            "name": format!("weak point {n}"),
            "hint": "",
            "ac_mod": -2,
            "vuln": {},
        }));
        self.write_kit_weak_points(rows);
        self.seed_kit_enemy_drafts();
        self.show_flash("Weak point added.");
    }

    pub fn remove_kit_weak_point(&mut self, index: usize) {
        let mut rows = self.kit_weak_points();
        if index >= rows.len() {
            return;
        }
        rows.remove(index);
        self.write_kit_weak_points(rows);
        self.seed_kit_enemy_drafts();
    }

    pub fn set_kit_weak_point_field(&mut self, index: usize, field: &str, value: &str) {
        let mut rows = self.kit_weak_points();
        let Some(entry) = rows.get_mut(index).and_then(|row| row.as_object_mut()) else {
            return;
        };
        let trimmed = value.trim();
        match field {
            "id" | "name" | "hint" => {
                entry.insert(field.into(), trimmed.into());
            }
            "ac_mod" => {
                if let Ok(n) = trimmed.parse::<i64>() {
                    entry.insert("ac_mod".into(), n.into());
                } else if trimmed.is_empty() {
                    entry.insert("ac_mod".into(), 0.into());
                }
            }
            "vuln" => {
                let map = parse_tag_map(trimmed);
                if map.is_empty() {
                    entry.remove("vuln");
                } else {
                    entry.insert("vuln".into(), serde_json::Value::Object(map));
                }
            }
            "on_hit_status" => {
                if trimmed.is_empty() {
                    entry.remove("on_hit");
                } else {
                    entry.insert("on_hit".into(), serde_json::json!({ "status": trimmed }));
                }
            }
            _ => return,
        }
        self.write_kit_weak_points(rows);
    }

    pub(super) fn kit_weak_points(&self) -> Vec<serde_json::Value> {
        let raw = self
            .drafts
            .get("weak_points")
            .map(|edit| edit.text.as_str())
            .unwrap_or("[]");
        match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(serde_json::Value::Array(rows)) => rows,
            _ => Vec::new(),
        }
    }

    pub(super) fn write_kit_weak_points(&mut self, rows: Vec<serde_json::Value>) {
        let text = if rows.is_empty() {
            String::new()
        } else {
            serde_json::to_string_pretty(&serde_json::Value::Array(rows))
                .unwrap_or_else(|_| "[]".into())
        };
        self.drafts
            .insert("weak_points".into(), TextEdit::new(&text));
        self.commit_selection();
    }

    pub(super) fn seed_kit_enemy_drafts(&mut self) {
        self.drafts
            .retain(|key, _| !key.starts_with("at.") && !key.starts_with("wp."));
        if self
            .open_book_doc()
            .is_some_and(|book| book.older_family() == "storyteller")
        {
            for field in ["pool", "soak"] {
                self.drafts
                    .entry(field.to_string())
                    .or_insert_with(|| TextEdit::new("0"));
            }
        }
        for field in ["resist", "vuln"] {
            let text = self
                .drafts
                .get(field)
                .map(|edit| edit.text.clone())
                .unwrap_or_default();
            let pretty = match serde_json::from_str::<serde_json::Value>(&text) {
                Ok(serde_json::Value::Object(map)) => {
                    format_tag_map(&serde_json::Value::Object(map))
                }
                _ => text,
            };
            self.drafts
                .insert(format!("er.{field}"), TextEdit::new(&pretty));
        }
        for (index, row) in self.kit_attack_table().into_iter().enumerate() {
            let obj = row.as_object();
            for field in ["band", "name", "damage", "line"] {
                let value = obj
                    .and_then(|m| m.get(field))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                self.drafts
                    .insert(format!("at.{index}.{field}"), TextEdit::new(value));
            }
            let sanity = obj
                .and_then(|m| m.get("sanity"))
                .map(|v| v.to_string())
                .unwrap_or_default();
            self.drafts
                .insert(format!("at.{index}.sanity"), TextEdit::new(&sanity));
        }
        for (index, row) in self.kit_weak_points().into_iter().enumerate() {
            let obj = row.as_object();
            for field in ["id", "name", "hint"] {
                let value = obj
                    .and_then(|m| m.get(field))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                self.drafts
                    .insert(format!("wp.{index}.{field}"), TextEdit::new(value));
            }
            let ac = obj
                .and_then(|m| m.get("ac_mod"))
                .map(|v| v.to_string())
                .unwrap_or_else(|| "0".into());
            self.drafts
                .insert(format!("wp.{index}.ac_mod"), TextEdit::new(&ac));
            let vuln = obj
                .and_then(|m| m.get("vuln"))
                .map(format_tag_map)
                .unwrap_or_default();
            self.drafts
                .insert(format!("wp.{index}.vuln"), TextEdit::new(&vuln));
            let status = obj
                .and_then(|m| m.get("on_hit"))
                .and_then(|v| v.get("status"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            self.drafts
                .insert(format!("wp.{index}.on_hit_status"), TextEdit::new(status));
        }
    }
}
