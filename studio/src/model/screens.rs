//! The chapters of a book and the blocks on its screens.

use super::*;

impl Studio {
    pub fn open_chapter(&mut self, id: &str) {
        if self
            .pending_delete
            .as_deref()
            .is_some_and(|key| key.starts_with("remove-chapter:"))
        {
            self.pending_delete = None;
        }
        self.editor_menu.clear();
        self.rest_rules_nav();
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.chapter = id.to_string();
        let entry = self
            .open_book_doc()
            .and_then(|b| b.chapters.iter().find(|c| c.id == id))
            .and_then(|c| c.entries.first().map(|e| e.id.clone()));
        self.selection = match (self.book.clone(), entry) {
            (Some(book), Some(entry)) => Selection::Entry {
                book,
                chapter: id.to_string(),
                id: entry,
            },
            _ => Selection::None,
        };
        self.draft_mut("@rules.focus").text = "book".into();
        if !self.drafts.contains_key("@book.find") {
            self.drafts.insert("@book.find".into(), TextEdit::new(""));
        }
        let title = self
            .current_chapter()
            .map(|chapter| chapter.title.clone())
            .unwrap_or_default();
        self.draft_mut("@book.chapter-title").text = title;
        self.load_fields();
    }

    pub fn select_screen_face(&mut self, face: DeskFace) {
        if self.designer.face != face {
            self.designer.face = face;
            self.designer.tab.clear();
            self.designer.hover = None;
            self.selection = Selection::None;
        }
    }

    pub fn select_screen_tab(&mut self, zone: &str) {
        self.designer.tab = zone.into();
    }

    pub fn select_screen_block(&mut self, face: DeskFace, id: &str) {
        self.overview = false;
        self.screens = true;
        self.engine = false;
        self.selection = Selection::ScreenBlock {
            face: face.screen_id().into(),
            id: id.to_string(),
        };
    }

    pub fn place_screen_block(&mut self, face: DeskFace, id: &str, at: &ScreenInsertion) -> bool {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to change its layout.".into();
            return false;
        }
        if !self.screen_block_can_move(face, id, &at.zone) {
            return false;
        }
        let Some(book_id) = self.book.clone() else {
            return false;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return false;
        };
        let add = book
            .component_catalog
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| ScreenBlock {
                id: entry.id.clone(),
                title: entry.title.clone(),
            });
        let zones = book.screens.zones_mut(face);
        let Some(dest) = zones.iter().position(|zone| zone.id == at.zone) else {
            return false;
        };
        let from = zones.iter().enumerate().find_map(|(zone, item)| {
            item.blocks
                .iter()
                .position(|block| block.id == id)
                .map(|index| (zone, index))
        });
        if at.index > zones[dest].blocks.len() || (from.is_none() && add.is_none()) {
            return false;
        }
        let insertion = at.index
            - usize::from(from.is_some_and(|(zone, index)| zone == dest && index < at.index));
        if from == Some((dest, insertion)) {
            return false;
        }
        let history = self.designer.undo.entry(book_id).or_default();
        if history.len() == 32 {
            history.remove(0);
        }
        history.push((face, zones.clone()));
        let block = match from {
            Some((zone, index)) => zones[zone].blocks.remove(index),
            None => add.expect("catalog entry checked before editing"),
        };
        zones[dest].blocks.insert(insertion, block);
        self.select_screen_block(face, id);
        if at.zone != "off" {
            self.select_screen_tab(&at.zone);
        }
        self.dirty = true;
        self.status = "Layout draft. Save to use this arrangement on the table.".into();
        true
    }

    pub fn screen_block_can_move(&self, face: DeskFace, id: &str, zone: &str) -> bool {
        let Some(book) = self.open_book_doc() else {
            return false;
        };
        if let Some(component) = book.component_catalog.iter().find(|entry| entry.id == id) {
            return component
                .faces
                .get(face.screen_id())
                .is_some_and(|placement| placement.zones.iter().any(|allowed| allowed == zone));
        }
        // Old projections lack a catalog. Preserve the legacy Hands/Journal migration.
        !(face == DeskFace::Player && zone == "play" && matches!(id, "hands" | "journal"))
    }

    pub fn undo_screen_layout(&mut self) {
        let Some(book_id) = self.book.as_ref() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| &book.id == book_id) else {
            return;
        };
        let Some((face, previous)) = self.designer.undo.get_mut(book_id).and_then(Vec::pop) else {
            return;
        };
        *book.screens.zones_mut(face) = previous;
        self.select_screen_face(face);
        self.selection = Selection::None;
        self.dirty = true;
        self.status = "Layout edit undone. Save to publish the current arrangement.".into();
    }

    pub fn select_entry(&mut self, id: &str) {
        self.editor_menu.clear();
        let Some(book) = self.book.clone() else {
            return;
        };
        self.selection = Selection::Entry {
            book,
            chapter: self.chapter.clone(),
            id: id.to_string(),
        };
        self.load_fields();
    }
}
