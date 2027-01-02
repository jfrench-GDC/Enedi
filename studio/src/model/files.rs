//! Checking, saving, copying, and opening a document.

use super::*;

impl Studio {
    pub fn check(&mut self) {
        if self.surface == Surface::Rules {
            if self.engine && self.book.is_some() {
                if let Some(draft) = self.engine_draft() {
                    let result = draft
                        .spec()
                        .and_then(|spec| crate::catalog::check_kernel(&spec));
                    self.engine_edit().note = match result {
                        Ok(_) => "Engine draft is valid. Save to publish the settings.".into(),
                        Err(error) => error,
                    };
                }
                return;
            }
            if let Some(book) = self.open_book_doc() {
                self.status = match self.rules_with_drafts(book) {
                    Ok(_) => {
                        "Draft field types look valid. Save to apply the shared profile.".into()
                    }
                    Err(error) => error,
                };
                return;
            }
        }
        if self.surface == Surface::Board
            && self.open_scenario().is_some_and(|s| !s.file.is_empty())
        {
            self.apply_board(true);
            return;
        }
        self.status = self.check_report();
    }

    pub fn save(&mut self) {
        if self.surface == Surface::Rules {
            if !self.book_editable() {
                self.status = "Catalog ruleset — make a copy to edit.".into();
                return;
            }
            // Engine workspace can hold a declarative draft and/or profile values.
            let engine_draft_dirty = self.engine
                && self.engine_draft().is_some_and(|draft| draft.dirty())
                && self.open_book_doc().is_some_and(|book| !book.built_in);
            if engine_draft_dirty {
                self.save_engine();
                if !self.dirty {
                    return;
                }
            }
            if self.open_book_doc().is_none() {
                self.status = "Choose a ruleset to save.".into();
                return;
            }
            if let Err(error) = crate::chargen::fold_into_book(self) {
                self.status = format!("Not written. {error}");
                return;
            }
            if cfg!(test) {
                self.status = "Not written. Use an isolated rules profile to test saving.".into();
                return;
            }
            let Some(book) = self.open_book_doc() else {
                self.status = "Choose a ruleset to save.".into();
                return;
            };
            let book = match self.rules_with_drafts(book) {
                Ok(book) => book,
                Err(error) => {
                    self.status = error;
                    return;
                }
            };
            match crate::catalog::save_rules(&book, self.catalog_owner()) {
                Ok(saved) => {
                    if let Some(book) = self.books.iter_mut().find(|book| book.id == saved.id) {
                        *book = saved;
                        self.designer.undo.remove(&book.id);
                    }
                    self.dirty = false;
                    self.pending_delete = None;
                    self.load_fields();
                    self.seed_rules_rail();
                    let revision = self
                        .open_book_doc()
                        .map_or("", |book| book.revision.get(..8).unwrap_or(&book.revision));
                    self.status = format!("Rules profile saved ({revision}).");
                    self.show_flash("Rules profile saved.");
                }
                Err(error) => self.status = format!("Not written. {error}"),
            }
            return;
        }
        if self.surface == Surface::Board && !cfg!(test) {
            if !self.scenario_editable() {
                self.status = "Catalog scenario — make a copy to edit.".into();
                return;
            }
            self.apply_board(false);
        } else {
            self.status = "Not written. Use an isolated scenario to test saving.".into();
        }
    }

    pub fn reset_rules_profile(&mut self) {
        let Some(book) = self.open_book_doc().filter(|book| book.built_in).cloned() else {
            return;
        };
        let confirmation = format!("reset-rules:{}", book.id);
        if self.pending_delete.as_deref() != Some(&confirmation) {
            self.pending_delete = Some(confirmation);
            self.status =
                "Restore the built-in profile? This removes the saved override and this draft."
                    .into();
            return;
        }
        self.pending_delete = None;
        if cfg!(test) {
            return;
        }
        match crate::catalog::reset_rules(&book) {
            Ok(restored) => {
                if let Some(book) = self.books.iter_mut().find(|book| book.id == restored.id) {
                    *book = restored;
                }
                self.dirty = false;
                self.selection = Selection::None;
                self.load_fields();
                self.seed_rules_rail();
                self.designer.undo.remove(&book.id);
                self.engine_drafts.remove(&book.id);
                self.status = "Built-in Rules defaults restored.".into();
            }
            Err(error) => self.status = format!("Not reset. {error}"),
        }
    }

    pub(super) fn apply_board(&mut self, dry: bool) {
        let Some(scene) = self.open_scenario() else {
            self.status = "Choose a scenario.".into();
            return;
        };
        if !dry && !self.scenario_editable() {
            self.status = "Catalog scenario — make a copy to edit.".into();
            return;
        }
        let as_owner = self.catalog_owner();
        let path = crate::hold::scenarios_dir().join(&scene.file);
        let prefix = if dry { "Check" } else { "Not written." };
        let reply = match crate::catalog::apply_board(scene, dry, as_owner) {
            Ok(reply) => reply,
            Err(error) => {
                self.status = format!("{prefix} {error}");
                return;
            }
        };
        let messages = |key| {
            reply
                .get(key)
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_str)
                .collect::<Vec<_>>()
                .join(" · ")
        };
        if reply.get("ok").and_then(serde_json::Value::as_bool) != Some(true) {
            self.status = format!("{prefix} {}", messages("issues"));
            return;
        }
        let warnings = messages("warnings");
        if dry {
            self.status = self.check_report();
        } else {
            if let Some(reloaded) = crate::catalog::read_scenario(&path) {
                // Reading the saved file back is not an edit, so undo and redo stay as they are.
                let open = self.scenario.clone();
                if let Some(scene) = self
                    .scenarios
                    .iter_mut()
                    .find(|scene| Some(&scene.id) == open.as_ref())
                {
                    *scene = reloaded;
                }
                self.load_fields();
            }
            self.dirty = false;
            self.status = if let Some(revision) =
                reply.get("revision").and_then(serde_json::Value::as_str)
            {
                let revision = revision.get(..8).unwrap_or(revision);
                let live = self
                    .desk
                    .as_ref()
                    .filter(|desk| Some(&desk.scenario_id) == self.scenario.as_ref())
                    .and(self.table_state.as_ref())
                    .and_then(|state| state.get("scenario_revision"))
                    .and_then(serde_json::Value::as_str)
                    .map(|live| format!(" Live scenario: {}.", live.get(..8).unwrap_or(live)))
                    .unwrap_or_default();
                format!(
                    "Saved revision {revision}.{live} Start a new campaign to rebuild from the saved scenario."
                )
            } else {
                "Scenario is already up to date.".into()
            };
        }
        if !warnings.is_empty() {
            // Full warning list lives in status for the inspector; the toolbar summarizes it.
            self.status.push_str("\n\nWarnings:\n");
            for warning in warnings.split(" · ").filter(|part| !part.is_empty()) {
                self.status.push_str("• ");
                self.status.push_str(warning.trim());
                self.status.push('\n');
            }
        }
    }

    pub fn write_ruleset(&mut self) {
        let name = self.draft_name.text.trim().to_string();
        let id = slug(&name);
        if id.is_empty() {
            self.status = "Name the ruleset to write it down.".into();
            return;
        }
        if self.books.iter().any(|b| b.id == id) {
            self.status = format!("{name} is already on the shelf.");
            return;
        }
        let family = self.draft_family.clone();
        let source = self
            .starting_books()
            .find(|book| book.id == family)
            .cloned();
        if let Some(source) = source {
            if self.keep_rules_draft() {
                self.new_ruleset = false;
                self.add_copy(source, id, name);
                self.draft_name = TextEdit::new("");
                self.show_design(DesignTool::Engine);
            }
            return;
        }
        let blank = self.families.iter().find(|row| row.id == family);
        let Some(template) = blank.filter(|row| row.id == "blank") else {
            self.status = "Choose what this ruleset starts from.".into();
            return;
        };
        let says = template.says.clone();
        let chapters = template.chapters.clone();
        if !self.keep_rules_draft() {
            return;
        }
        self.new_ruleset = false;
        self.engine_drafts.remove(&id);
        self.books.push(Book {
            id: id.clone(),
            name,
            family,
            says,
            art: String::new(),
            credit: Credits::owned_by(&self.account.name),
            runs: false,
            chapters,
            screens: Screens::default(),
            component_catalog: Vec::new(),
            revision: String::new(),
            flags: Default::default(),
            built_in: false,
            mechanics: Default::default(),
            wait_lines: Default::default(),
            ruling_custom: false,
            ruling_sections: Vec::new(),
            kernels: None,
            runtime_status: "book_only".into(),
            kit: RulesKit::default(),
            world: serde_json::json!({}),
            characters: Vec::new(),
            forked_from: String::new(),
            character_library: serde_json::Value::Null,
            character: serde_json::Value::Null,
            creation: serde_json::Value::Null,
            procedures_origin: String::new(),
            procedures_revision: String::new(),
            procedures_intent: String::new(),
            advice: Vec::new(),
            cases: Vec::new(),
        });
        self.draft_name = TextEdit::new("");
        self.open_rules_book(&id);
        // A new ruleset starts at the part that decides the rest: how it rolls.
        self.show_design(DesignTool::Engine);
        self.dirty = true;
        self.status =
            "Unsaved ruleset. It does not roll yet: add rules and compilation writes the plan."
                .into();
    }

    /// What a new ruleset can start from: every game on the shelf that plays by steps
    /// an author can edit, shipped or their own.
    pub fn starting_books(&self) -> impl Iterator<Item = &Book> {
        self.books.iter().filter(|book| book.plays_by_steps())
    }

    /// Who may edit a catalog ruleset or scenario in place.
    ///
    /// A platform admin may. So may the person running Studio from this checkout:
    /// they are the builder of the catalog. A packaged app still requires the
    /// admin role. Tests stay guests unless they sign in, so the copy path stays covered.
    pub fn catalog_owner(&self) -> bool {
        if self.platform.admin
            || self
                .platform
                .session
                .as_ref()
                .is_some_and(|session| session.is_admin_role())
        {
            return true;
        }
        !cfg!(test) && !crate::hold::is_packaged()
    }

    pub fn book_editable(&self) -> bool {
        self.open_book_doc()
            .is_some_and(|book| !book.built_in || self.catalog_owner())
    }

    /// A blank ruleset the author can change. Built-in books stay on their own compiler.
    pub fn blank_authoring(&self) -> bool {
        self.open_book_doc()
            .is_some_and(|book| book.holds_its_rules() && !book.built_in)
    }

    /// Book and Engine share the entry id. Runs is whether that id is a procedure.
    pub fn open_entry_in_engine(&mut self, id: &str) {
        let runs = self
            .mechanic("procedures")
            .and_then(|doc| {
                doc.get("procedures")
                    .and_then(|value| value.as_array())
                    .cloned()
            })
            .is_some_and(|rows| {
                rows.iter()
                    .any(|row| row.get("id").and_then(|value| value.as_str()) == Some(id))
            });
        self.show_engine_procedures();
        if runs {
            crate::procedure_ui::open_procedure(self, id);
            self.status = format!("{id} is open in Engine.");
        } else {
            self.status = format!("{id} has no procedure yet.");
        }
    }

    /// The next save's instruction for the procedure document.
    pub fn set_procedures_intent(&mut self, intent: &str) {
        if !self.book_editable() || !matches!(intent, "keep" | "replace" | "clear") {
            return;
        }
        let Some(id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == id) else {
            return;
        };
        book.procedures_intent = intent.into();
        self.dirty = true;
        self.status = match intent {
            "replace" => "Save will store this procedure document.".into(),
            "clear" => "Save will remove the stored procedure document. A copy is kept.".into(),
            _ => "Save will keep the stored procedure document.".into(),
        };
    }

    pub fn scenario_editable(&self) -> bool {
        self.open_scenario()
            .is_some_and(|scene| !scene.built_in || self.catalog_owner())
    }

    pub(crate) fn refuse_locked_scenario(&mut self) -> bool {
        if self.scenario_editable() {
            return false;
        }
        if self.open_scenario().is_some() {
            self.status = "Catalog scenario — make a copy to edit.".into();
            return true;
        }
        false
    }

    pub fn set_book_credit_field(&mut self, role: &str, value: String) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let trimmed = value.trim().chars().take(80).collect::<String>();
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let slot = match role {
            "designer" => &mut book.credit.designer,
            "author" => &mut book.credit.author,
            "publisher" => &mut book.credit.publisher,
            "developer" => &mut book.credit.developer,
            _ => return,
        };
        if *slot == trimmed {
            return;
        }
        *slot = trimmed;
        self.dirty = true;
    }

    pub fn set_scenario_credit_field(&mut self, role: &str, value: String) {
        if !self.scenario_editable() {
            self.status = "Catalog scenario — make a copy to edit.".into();
            return;
        }
        let trimmed = value.trim().chars().take(80).collect::<String>();
        let Some(scene) = self.open_scenario_mut() else {
            return;
        };
        let slot = match role {
            "designer" => &mut scene.credit.designer,
            "author" => &mut scene.credit.author,
            "publisher" => &mut scene.credit.publisher,
            "developer" => &mut scene.credit.developer,
            _ => return,
        };
        if *slot == trimmed {
            return;
        }
        *slot = trimmed;
        self.dirty = true;
    }

    /// Fork a catalog ruleset into an editable copy; retains original designer/publisher.
    pub fn duplicate_ruleset(&mut self, id: &str) {
        if !self.keep_rules_draft() {
            return;
        }
        let Some(source) = self.books.iter().find(|book| book.id == id).cloned() else {
            self.status = "Ruleset not found.".into();
            return;
        };
        let base_name = format!("{} copy", source.name);
        let mut stem = slug(&base_name);
        if stem.is_empty() {
            stem = format!("{}-copy", source.id);
        }
        let mut n = 2;
        let mut new_id = stem.clone();
        while self.books.iter().any(|book| book.id == new_id) {
            new_id = format!("{stem}-{n}");
            n += 1;
        }
        let name = if n == 2 {
            base_name
        } else {
            format!("{} copy ({})", source.name, n - 1)
        };
        self.add_copy(source, new_id, name);
    }

    /// Put an author's own copy of a ruleset on the shelf and open it.
    fn add_copy(&mut self, mut book: Book, id: String, name: String) {
        if book.forked_from.is_empty() {
            book.forked_from = book.id.clone();
        }
        book.id = id.clone();
        book.name = name;
        book.built_in = false;
        if book.plays_by_steps() {
            book.runtime_status = "procedures".into();
        }
        book.revision.clear();
        book.credit = Credits::from_fork(&book.credit, &self.account.name);
        crate::chargen::fork_cast(&mut book);
        self.engine_drafts.remove(&id);
        self.books.push(book);
        self.open_rules_book(&id);
        self.rules_mine = true;
        self.dirty = true;
        self.status = "Editable copy created.".into();
        self.show_flash("Editable copy created.");
    }

    /// A blank scenario for the open ruleset. The shelf falls back to a catalog ruleset.
    /// The New scenario button. It asks for a name and a ruleset before it writes a file.
    pub fn ask_new_scenario(&mut self) {
        let books = self.scenario_books();
        let has = |id: &str| books.iter().any(|(book, _, _)| book == id);
        let open = self
            .book
            .clone()
            .filter(|id| self.surface == Surface::Rules && has(id));
        let start = open
            .or_else(|| has("dicebound").then(|| "dicebound".to_string()))
            .or_else(|| books.first().map(|(id, _, _)| id.clone()));
        let Some(start) = start else {
            self.status = "Make a ruleset that runs first. A scenario needs one.".into();
            return;
        };
        self.status.clear();
        self.draft_name = TextEdit::new("");
        self.scenario_start = start.clone();
        self.new_scenario = Some(start);
    }

    /// Rulesets a scenario can run on: id, name and its line.
    pub fn scenario_books(&self) -> Vec<(String, String, String)> {
        self.books
            .iter()
            .filter(|book| book.runs && !self.book_archived(&book.id))
            .map(|book| {
                let name = if book.name.trim().is_empty() {
                    book.id.clone()
                } else {
                    book.name.clone()
                };
                // An empty book's line would say that nothing is written yet.
                let says = if book.family == "blank" {
                    String::new()
                } else {
                    book.says.clone()
                };
                (book.id.clone(), name, says)
            })
            .collect()
    }

    pub fn write_scenario(&mut self) {
        let Some(ruleset) = self.new_scenario.clone() else {
            return;
        };
        let typed = self.draft_name.text.trim().to_string();
        let base = if typed.is_empty() {
            "Untitled scenario".to_string()
        } else {
            typed
        };
        let mut n = 1;
        let (id, title) = loop {
            let title = if n == 1 {
                base.clone()
            } else {
                format!("{base} {n}")
            };
            let id = match slug(&title) {
                id if id.is_empty() => format!("scenario-{n}"),
                id => id,
            };
            if !self
                .scenarios
                .iter()
                .any(|scene| scene.id == id || scene.file == format!("{id}.yaml"))
            {
                break (id, title);
            }
            n += 1;
        };
        if cfg!(test) {
            self.status = "Not written. Use an isolated scenario folder to test creating.".into();
            return;
        }
        match crate::catalog::create_scenario(&id, &title, &ruleset) {
            Ok(mut scene) => {
                scene.built_in = false;
                if scene.credit.author.is_empty() && !self.account.name.trim().is_empty() {
                    scene.credit.author = self.account.name.trim().to_string();
                }
                let new_id = scene.id.clone();
                self.scenarios.push(scene);
                self.archived_view = false;
                self.new_scenario = None;
                self.open_scenario_board(&new_id);
                self.show_flash(&format!("{title} created."));
            }
            Err(error) => self.status = format!("Could not create a scenario. {error}"),
        }
    }

    /// Fork a catalog scenario into an editable copy; retains original designer/publisher.
    pub fn duplicate_scenario(&mut self, id: &str) {
        let Some(source) = self.scenarios.iter().find(|scene| scene.id == id).cloned() else {
            self.status = "Scenario not found.".into();
            return;
        };
        let base_title = format!("{} copy", source.title);
        let mut stem = slug(&base_title);
        if stem.is_empty() {
            stem = format!("{}-copy", source.id);
        }
        let mut n = 2;
        let mut new_id = stem.clone();
        while self.scenarios.iter().any(|scene| scene.id == new_id) {
            new_id = format!("{stem}-{n}");
            n += 1;
        }
        let title = if n == 2 {
            base_title
        } else {
            format!("{} copy ({})", source.title, n - 1)
        };
        if cfg!(test) {
            let mut scene = source;
            scene.id = new_id.clone();
            scene.title = title;
            scene.file = format!("{new_id}.yaml");
            scene.built_in = false;
            scene.credit = Credits::from_fork(&scene.credit, &self.account.name);
            self.scenarios.push(scene);
            self.open_scenario_board(&new_id);
            self.dirty = true;
            self.status = "Editable copy created.".into();
            return;
        }
        let credit = Credits::from_fork(&source.credit, &self.account.name);
        match crate::catalog::copy_scenario(&source, &new_id, &title, &credit) {
            Ok(copy) => {
                let id = copy.id.clone();
                self.scenarios.push(copy);
                self.open_scenario_board(&id);
                self.dirty = false;
                self.status = "Editable copy created.".into();
                self.show_flash("Editable copy created.");
            }
            Err(error) => self.status = format!("Could not copy. {error}"),
        }
    }

    pub fn open_scenario(&self) -> Option<&Scenario> {
        let id = self.scenario.as_deref()?;
        self.scenarios.iter().find(|s| s.id == id)
    }

    pub fn open_book_doc(&self) -> Option<&Book> {
        let id = self.book.as_deref()?;
        self.books.iter().find(|b| b.id == id)
    }

    pub fn current_chapter(&self) -> Option<&Chapter> {
        self.open_book_doc()?
            .chapters
            .iter()
            .find(|c| c.id == self.chapter)
    }

    pub(crate) fn open_scenario_mut(&mut self) -> Option<&mut Scenario> {
        self.remember_board();
        let id = self.scenario.clone()?;
        self.scenarios.iter_mut().find(|s| s.id == id)
    }
}
