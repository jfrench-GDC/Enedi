//! The dice tray, and the ability scores a new character rolls with it.

use super::*;

impl Studio {
    pub fn seed_forge(&mut self) {
        // Always match the live die_count / die_sides, even when vitals were
        // already seeded — a rules save can reopen Bind with a new shape.
        self.ensure_forge_slots();
        if self.forge_seeded {
            return;
        }
        let Some(state) = self.table_state.as_ref() else {
            return;
        };
        let budget = state
            .get("pc")
            .and_then(|pc| pc.get("vitals_budget"))
            .and_then(|value| value.as_i64())
            .unwrap_or(25) as i32;
        let hp = state
            .get("pc")
            .and_then(|pc| pc.get("hp"))
            .and_then(|value| value.as_i64())
            .unwrap_or(15) as i32;
        let sanity = state
            .get("pc")
            .and_then(|pc| pc.get("sanity"))
            .and_then(|value| value.as_i64())
            .unwrap_or(10) as i32;
        if budget > 1 && hp >= 1 && sanity >= 1 && hp + sanity == budget {
            self.forge_hp = hp;
            self.forge_sanity = sanity;
        } else if budget > 1 {
            self.forge_hp = (budget - 1).min(15).max(1);
            self.forge_sanity = budget - self.forge_hp;
        }
        self.ensure_forge_slots();
        self.forge_seeded = true;
    }

    /// Die count, faces per die, icon slots per face, and point budget from the live book.
    pub fn forge_shape(&self) -> (usize, usize, usize, i32) {
        let book = crate::desk::rules_book_for(self);
        let int = |key: &str, fallback: i64| {
            book.and_then(|book| book.mechanics.get(key))
                .and_then(|value| value.as_i64().or_else(|| value.as_f64().map(|n| n as i64)))
                .unwrap_or(fallback)
                .max(1) as usize
        };
        let budget = book
            .and_then(|book| book.mechanics.get("point_budget"))
            .and_then(|value| value.as_i64().or_else(|| value.as_f64().map(|n| n as i64)))
            .unwrap_or(10)
            .max(0) as i32;
        let die_count = int("die_count", 2);
        let die_sides = int("die_sides", 6);
        let face_cap = int("face_cap", 3);
        (die_count, die_sides, face_cap, budget)
    }

    pub fn forge_attrs(&self) -> Vec<String> {
        let book = crate::desk::rules_book_for(self);
        let mut attrs = book
            .and_then(|book| book.mechanics.get("attributes"))
            .and_then(|value| value.as_array())
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row.as_str().map(str::to_owned))
                    .filter(|name| !name.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if attrs.is_empty() {
            attrs = vec![
                "Brawn".into(),
                "Finesse".into(),
                "Vision".into(),
                "Insight".into(),
            ];
        }
        attrs
    }

    pub fn ensure_forge_slots(&mut self) {
        let (dies, sides, slots, _) = self.forge_shape();
        let need = dies * sides * slots;
        if self.forge_slots.len() != need {
            self.forge_slots.resize(need, String::new());
        }
    }

    pub fn select_forge_face(&mut self, die: usize, face: usize) {
        self.ensure_forge_slots();
        self.forge_die = die;
        self.forge_face = face;
    }

    pub(super) fn forge_face_span(&self) -> (usize, usize, usize) {
        let (_dies, sides, slots, _) = self.forge_shape();
        let start = self.forge_die * sides * slots + self.forge_face * slots;
        (start, slots, slots)
    }

    pub fn forge_face_count(&self, attribute: &str) -> i64 {
        let (start, slots, _) = self.forge_face_span();
        self.forge_slots
            .iter()
            .skip(start)
            .take(slots)
            .filter(|slot| slot.as_str() == attribute)
            .count() as i64
    }

    pub fn forge_face_sum(&self) -> i64 {
        let (start, slots, _) = self.forge_face_span();
        self.forge_slots
            .iter()
            .skip(start)
            .take(slots)
            .filter(|slot| !slot.is_empty())
            .count() as i64
    }

    /// Set one attribute on the selected face. The count stays positive, and
    /// the face sum stays within the authored cap.
    pub fn set_forge_face_count(&mut self, attribute: &str, count: i64) {
        self.ensure_forge_slots();
        let (_dies, sides, cap, _) = self.forge_shape();
        let cap = cap as i64;
        if count < 0 {
            self.status = "A face count is zero or a positive number.".into();
            return;
        }
        let current = self.forge_face_count(attribute);
        if count == current {
            return;
        }
        let next_sum = self.forge_face_sum() - current + count;
        if next_sum > cap {
            self.status = format!("A face may hold at most {cap} points.");
            return;
        }
        let start = self.forge_die * sides * cap as usize + self.forge_face * cap as usize;
        let mut kept: Vec<String> = self
            .forge_slots
            .iter()
            .skip(start)
            .take(cap as usize)
            .filter(|slot| !slot.is_empty() && slot.as_str() != attribute)
            .cloned()
            .collect();
        for _ in 0..count {
            kept.push(attribute.to_string());
        }
        while kept.len() < cap as usize {
            kept.push(String::new());
        }
        for (offset, value) in kept.into_iter().take(cap as usize).enumerate() {
            if start + offset < self.forge_slots.len() {
                self.forge_slots[start + offset] = value;
            }
        }
        self.status.clear();
    }

    pub fn forge_points(&self) -> i32 {
        self.forge_slots
            .iter()
            .filter(|slot| !slot.is_empty())
            .count() as i32
    }

    /// Kick the pool roll: layered dice hits + tumble now, request next.
    pub fn begin_dice_roll(&mut self) {
        // One roll may already be waiting. This press throws it, and its result
        // starts the tumble.
        if self.roll_waits() {
            self.desk_act("/api/act", serde_json::json!({"type": "continue_roll"}));
            return;
        }
        self.start_dice_tumble_n(self.pool_die_count(), crate::desk::DiceSfxKind::Pool);
        self.desk_act("/api/round", serde_json::json!({}));
    }

    pub(super) fn start_dice_tumble(&mut self) {
        self.start_dice_tumble_n(self.pool_die_count(), crate::desk::DiceSfxKind::Pool);
    }

    pub(super) fn start_dice_tumble_n(&mut self, count: usize, kind: crate::desk::DiceSfxKind) {
        let at = web_time::Instant::now();
        let until = at + std::time::Duration::from_millis(crate::desk::DICE_ROLL_MS);
        self.dice_sfx_kind = kind;
        self.dice_sfx_count = match kind {
            crate::desk::DiceSfxKind::Pool => count.clamp(1, 4),
            // Action / enemy / omen = 1; boss attacks = 2× d20. Never the pool cascade.
            crate::desk::DiceSfxKind::D20 => count.clamp(1, 2),
            crate::desk::DiceSfxKind::Hits => count.clamp(1, 12),
        };
        // Separate animation clocks — theater must not spin the pool well.
        self.dice_tumble_at = Some(at);
        match kind {
            crate::desk::DiceSfxKind::Pool => self.dice_until = Some(until),
            crate::desk::DiceSfxKind::D20 | crate::desk::DiceSfxKind::Hits => {
                self.theater_dice_until = Some(until)
            }
        }
        self.queue_dice_sfx();
    }

    /// Theater d20 / hits pool: tumble on the theater clock with the matching voice.
    pub fn ensure_theater_tumble(&mut self) {
        let Some((key, count)) = crate::desk::pending_theater_roll(self) else {
            return;
        };
        if self.theater_dice_mark.as_deref() == Some(key.as_str()) {
            return;
        }
        // A table that opens again shows its last throw at rest.
        let resting = self.theater_dice_mark.is_none()
            && key
                .strip_prefix("rolled-")
                .is_some_and(|number| number != "1");
        self.theater_dice_mark = Some(key);
        if resting {
            return;
        }
        self.start_dice_tumble_n(count, crate::desk::pending_theater_sfx_kind(self));
    }

    pub(super) fn dice_roll_takes(&self) -> Vec<String> {
        // 4×4 bank of single-die one-shots. Concurrent layers = die count on the table.
        const TAKES: &[&str] = &[
            "sfx-dice-01.mp3",
            "sfx-dice-02.mp3",
            "sfx-dice-03.mp3",
            "sfx-dice-04.mp3",
            "sfx-dice-05.mp3",
            "sfx-dice-06.mp3",
            "sfx-dice-07.mp3",
            "sfx-dice-08.mp3",
            "sfx-dice-09.mp3",
            "sfx-dice-10.mp3",
            "sfx-dice-11.mp3",
            "sfx-dice-12.mp3",
            "sfx-dice-13.mp3",
            "sfx-dice-14.mp3",
            "sfx-dice-15.mp3",
            "sfx-dice-16.mp3",
        ];
        TAKES
            .iter()
            .filter(|name| self.local_audio(name).is_some())
            .map(|name| (*name).to_string())
            .collect()
    }

    pub(super) fn pool_die_count(&self) -> usize {
        self.table_state
            .as_ref()
            .and_then(|state| state.get("pc"))
            .and_then(|pc| pc.get("dice"))
            .and_then(|dice| dice.as_array())
            .map(|dice| dice.len())
            .or_else(|| {
                self.table_state
                    .as_ref()
                    .and_then(|state| state.get("last_shown"))
                    .and_then(|shown| shown.as_array())
                    .map(|shown| shown.len())
            })
            .unwrap_or(4)
            .clamp(1, 4)
    }

    pub fn bind_dice(&mut self, skip: bool) {
        let hp = self.forge_hp;
        let sanity = self.forge_sanity;
        if skip {
            self.desk_act(
                "/api/character",
                serde_json::json!({ "skip": true, "hp": hp, "sanity": sanity }),
            );
            return;
        }
        self.ensure_forge_slots();
        let (dies, sides, slots, budget) = self.forge_shape();
        if self.forge_points() != budget {
            self.status = format!(
                "Face points must total {}, not {}.",
                budget,
                self.forge_points()
            );
            return;
        }
        let names = [
            "iron", "glass", "bone", "ash", "ember", "slate", "oak", "steel",
        ];
        let mut dice = Vec::new();
        let stride = sides * slots;
        for die in 0..dies {
            let mut faces = Vec::new();
            for face in 0..sides {
                let mut marks = serde_json::Map::new();
                for slot in 0..slots {
                    let index = die * stride + face * slots + slot;
                    let attr = self
                        .forge_slots
                        .get(index)
                        .map(String::as_str)
                        .unwrap_or("");
                    if attr.is_empty() {
                        continue;
                    }
                    let next = marks
                        .get(attr)
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0)
                        + 1;
                    marks.insert(attr.to_owned(), serde_json::json!(next));
                }
                if marks.is_empty() {
                    faces.push(serde_json::json!("blank"));
                } else {
                    faces.push(serde_json::Value::Object(marks));
                }
            }
            let id = names.get(die).copied().unwrap_or("die");
            let id = if die < names.len() {
                id.to_string()
            } else {
                format!("die{}", die + 1)
            };
            dice.push(serde_json::json!({ "id": id, "faces": faces }));
        }
        self.desk_act(
            "/api/character",
            serde_json::json!({ "dice": dice, "hp": hp, "sanity": sanity }),
        );
    }
}
