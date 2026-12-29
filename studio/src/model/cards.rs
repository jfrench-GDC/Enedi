//! The face of a kit card.

use super::*;

impl Studio {
    /// Ensure the open book has a card face for `kind` (Dicebound-quality defaults).
    pub fn ensure_kit_face(&mut self, kind: &str) {
        if !self.book_editable() {
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if book.kit.face_for(kind).is_some() {
            return;
        }
        let face = default_card_face(kind);
        book.kit.faces.insert(face.id.clone(), face);
        self.dirty = true;
    }

    pub fn select_card_slot(&mut self, id: &str) {
        self.card_slot = Some(id.to_string());
        let label = self
            .open_book_doc()
            .and_then(|book| book.kit.face_for(&self.kit_kind))
            .and_then(|face| face.slots.iter().find(|slot| slot.id == id))
            .map(|slot| slot.label.clone())
            .unwrap_or_default();
        self.draft_mut("card-slot-label").text = label;
    }

    pub fn nudge_card_slot(&mut self, dx: f32, dy: f32, dw: f32, dh: f32) {
        let kind = self.kit_kind.clone();
        let slot_id = self.card_slot.clone();
        let Some(slot_id) = slot_id else { return };
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(face) = book.kit.face_for_mut(&kind) else {
            return;
        };
        let Some(slot) = face.slots.iter_mut().find(|slot| slot.id == slot_id) else {
            return;
        };
        slot.x = (slot.x + dx).clamp(0.0, 0.95);
        slot.y = (slot.y + dy).clamp(0.0, 0.95);
        slot.w = (slot.w + dw).clamp(0.08, 1.0 - slot.x);
        slot.h = (slot.h + dh).clamp(0.04, 1.0 - slot.y);
        self.dirty = true;
    }

    /// Set one edge of the selected slot exactly, as a percentage of the card.
    pub fn set_card_slot_geom(&mut self, field: &str, percent: i64) {
        let kind = self.kit_kind.clone();
        let Some(slot_id) = self.card_slot.clone() else {
            return;
        };
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(face) = book.kit.face_for_mut(&kind) else {
            return;
        };
        let Some(slot) = face.slots.iter_mut().find(|slot| slot.id == slot_id) else {
            return;
        };
        let value = (percent as f32 / 100.0).clamp(0.0, 1.0);
        match field {
            "x" => slot.x = value.min(0.95),
            "y" => slot.y = value.min(0.95),
            "w" => slot.w = value.clamp(0.08, 1.0),
            "h" => slot.h = value.clamp(0.04, 1.0),
            _ => return,
        }
        slot.w = slot.w.min(1.0 - slot.x).max(0.08_f32.min(1.0 - slot.x));
        slot.h = slot.h.min(1.0 - slot.y).max(0.04_f32.min(1.0 - slot.y));
        self.dirty = true;
    }

    /// Resize the card the open kind is drawn on (design points).
    pub fn set_card_face_size(&mut self, width: Option<i64>, height: Option<i64>) {
        let kind = self.kit_kind.clone();
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(face) = book.kit.face_for_mut(&kind) else {
            return;
        };
        if let Some(w) = width {
            face.w = w.clamp(120, 800) as f32;
        }
        if let Some(h) = height {
            face.h = h.clamp(120, 1000) as f32;
        }
        self.dirty = true;
    }

    pub fn set_card_slot_bind(&mut self, bind: &str) {
        let kind = self.kit_kind.clone();
        let slot_id = self.card_slot.clone();
        let Some(slot_id) = slot_id else { return };
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(face) = book.kit.face_for_mut(&kind) else {
            return;
        };
        let Some(slot) = face.slots.iter_mut().find(|slot| slot.id == slot_id) else {
            return;
        };
        slot.bind = bind.to_string();
        self.dirty = true;
    }

    /// Rename the slot's caption. The bind, which is what the face paints, stays.
    pub fn set_card_slot_label(&mut self, label: &str) {
        let trimmed: String = label.trim().chars().take(40).collect();
        if trimmed.is_empty() {
            return;
        }
        let kind = self.kit_kind.clone();
        let slot_id = self.card_slot.clone();
        let Some(slot_id) = slot_id else { return };
        let updated = {
            let Some(book) = self
                .books
                .iter_mut()
                .find(|book| Some(&book.id) == self.book.as_ref())
            else {
                return;
            };
            let Some(face) = book.kit.face_for_mut(&kind) else {
                return;
            };
            let Some(slot) = face.slots.iter_mut().find(|slot| slot.id == slot_id) else {
                return;
            };
            slot.label = trimmed.clone();
            true
        };
        if updated {
            self.draft_mut("card-slot-label").text = trimmed;
            self.dirty = true;
        }
    }

    pub fn add_card_slot(&mut self, catalog_id: &str) {
        let kind = self.kit_kind.clone();
        self.ensure_kit_face(&kind);
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(face) = book.kit.face_for_mut(&kind) else {
            return;
        };
        let Some((id, label, bind, w, h)) = card_slot_catalog()
            .into_iter()
            .find(|(id, _, _, _, _)| *id == catalog_id)
        else {
            return;
        };
        if face.slots.iter().any(|slot| slot.id == id) {
            self.card_slot = Some(id.to_string());
            return;
        }
        let y = face
            .slots
            .iter()
            .map(|slot| slot.y + slot.h)
            .fold(0.06_f32, f32::max)
            .min(0.85);
        face.slots.push(CardSlot {
            id: id.to_string(),
            label: label.to_string(),
            bind: bind.to_string(),
            x: 0.08,
            y,
            w,
            h,
        });
        self.card_slot = Some(id.to_string());
        self.dirty = true;
    }

    pub fn remove_card_slot(&mut self) {
        let kind = self.kit_kind.clone();
        let slot_id = self.card_slot.clone();
        let Some(slot_id) = slot_id else { return };
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(face) = book.kit.face_for_mut(&kind) else {
            return;
        };
        face.slots.retain(|slot| slot.id != slot_id);
        self.card_slot = None;
        self.dirty = true;
    }

    pub fn reset_card_face(&mut self) {
        let kind = self.kit_kind.clone();
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let face = default_card_face(&kind);
        book.kit.faces.insert(face.id.clone(), face);
        self.card_slot = None;
        self.dirty = true;
        self.show_flash("Card layout restored.");
    }
}
