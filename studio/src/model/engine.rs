//! The Engine draft: starting one, trying it, and saving it.

use super::*;

impl Studio {
    pub(super) fn engine_template_named(&self, name: &str) -> Option<EngineSpec> {
        serde_json::from_value::<EngineSpec>(self.kernel_catalog.templates.get(name)?.clone())
            .ok()
            .filter(|spec| spec.supported(&self.kernel_catalog))
    }

    pub fn can_start_engine(&self) -> bool {
        self.can_start_engine_named(KernelSpec::HOST)
    }

    /// A custom book with no declarative kernel gets its plan from its rules.
    ///
    /// Starter buttons are not how that book begins to roll. A kernel draft
    /// already stored on the book (`kernels` / `declarative`) is unchanged.
    pub fn compiles_from_rules(&self) -> bool {
        self.open_book_doc().is_some_and(|book| {
            !book.built_in
                && book.kernels.is_none()
                && book.runtime_status != "declarative"
                && book.runtime_status != "authored"
                && book.runtime_status != "builtin"
                && book.runtime_status != "invalid"
        })
    }

    pub fn can_start_engine_named(&self, name: &str) -> bool {
        self.open_book_doc().is_some_and(|book| {
            !book.built_in
                && book.kernels.is_none()
                && book.runtime_status != "invalid"
                && book.runtime_status != "authored"
                && book.runtime_status != "builtin"
                && self.families.iter().any(|family| family.id == book.family)
        }) && self.engine_template_named(name).is_some()
    }

    /// Blank / written custom books can attach the authored success-pool runtime.
    pub fn can_enable_authored_pool(&self) -> bool {
        self.open_book_doc().is_some_and(|book| {
            !book.built_in
                && book.kernels.is_none()
                && book.runtime_status != "invalid"
                && book.runtime_status != "builtin"
                && book.family != "pool"
                && self.families.iter().any(|family| family.id == "pool")
        })
    }

    pub fn enable_authored_pool(&mut self) {
        if !self.can_enable_authored_pool() {
            return;
        }
        let Some(id) = self.book.clone() else { return };
        let Some(book) = self.books.iter_mut().find(|book| book.id == id) else {
            return;
        };
        book.family = "pool".into();
        self.engine_drafts.remove(&id);
        self.dirty = true;
        self.status = "Dice pool attached. Save to make Act roll Attribute+Skill.".into();
        self.save();
    }

    pub fn start_engine(&mut self) {
        self.start_engine_named(KernelSpec::HOST);
    }

    pub fn start_engine_named(&mut self, name: &str) {
        if self.engine_draft().is_none() && self.can_start_engine_named(name) {
            if let (Some(id), Some(spec)) = (self.book.clone(), self.engine_template_named(name)) {
                self.engine_drafts.insert(id, EngineDraft::new(spec, false));
            }
        }
        if self.engine_draft().is_some() {
            self.draft_mut("@engine.pane").text = "starter".into();
        }
    }

    pub fn engine_draft(&self) -> Option<&EngineDraft> {
        self.engine_drafts.get(self.book.as_ref()?)
    }

    pub fn engine_edit(&mut self) -> &mut EngineDraft {
        self.engine_drafts
            .get_mut(self.book.as_ref().expect("open Engine book"))
            .expect("Engine draft control without a draft")
    }

    pub fn discard_engine(&mut self) {
        let Some(id) = self.book.clone() else { return };
        if let Some(draft) = self.engine_drafts.remove(&id) {
            if let Some(spec) = draft.saved {
                self.engine_drafts.insert(id, EngineDraft::new(spec, true));
            }
        }
    }

    pub fn preview_engine(&mut self) {
        let Some(draft) = self.engine_draft() else {
            return;
        };
        if let Some(quorum) = &draft.quorum {
            let result = quorum.spec().and_then(|spec| {
                crate::catalog::preview_quorum(&spec, &draft.action, &quorum.sample_role)
            });
            if result.is_ok() {
                self.inspector.set_open(true);
            }
            let draft = self.engine_edit();
            draft.changed();
            match result {
                Ok(preview) => draft.quorum.as_mut().unwrap().preview = Some(preview),
                Err(error) => draft.note = error,
            }
            return;
        }
        let result = draft.spec().and_then(|spec| {
            let EngineSpec::Pool(spec) = spec else {
                unreachable!("Quorum preview is handled separately");
            };
            let action = spec.actions.iter().find(|action| action.id == draft.action);
            if action.is_none() && !draft.plays().any(|play| play.id == draft.action) {
                return Err("Select an action or card play to preview.".into());
            }
            let face = if action.is_some_and(|action| action.roll.is_some()) {
                engine_number(&draft.face, "Sample die face")?
            } else {
                1
            };
            crate::catalog::preview_kernel(&spec, &draft.action, face)
        });
        if result.is_ok() {
            self.inspector.set_open(true);
        }
        let draft = self.engine_edit();
        draft.changed();
        match result {
            Ok(preview) => draft.preview = Some(preview),
            Err(error) => draft.note = error,
        }
    }

    pub fn save_engine(&mut self) {
        let Some(draft) = self.engine_draft().filter(|draft| draft.dirty()) else {
            return;
        };
        let Some(book) = self.open_book_doc().filter(|book| !book.built_in) else {
            return;
        };
        let first = book.revision.is_empty();
        let result: Result<(Book, EngineSpec), String> = (|| {
            let spec = draft.spec()?;
            if !first
                && book.family != "quorum"
                && matches!(spec, EngineSpec::Quorum(_))
                && (self.dirty || {
                    let edited = self.rules_with_drafts(book)?;
                    edited.mechanics != book.mechanics || edited.wait_lines != book.wait_lines
                })
            {
                return Err(
                    "Save your Book and Screens changes before switching this ruleset to Quorum."
                        .into(),
                );
            }
            let book = if first {
                self.rules_with_drafts(book)?
            } else {
                book.clone()
            };
            let spec = crate::catalog::check_kernel(&spec)?;
            if cfg!(test) {
                return Err("Use an isolated rules profile to test saving.".into());
            }
            let saved = crate::catalog::save_kernel(&book, &spec)?;
            Ok((saved, spec))
        })();
        match result {
            Ok((saved, spec)) => {
                if let Some(book) = self.books.iter_mut().find(|book| book.id == saved.id) {
                    if first || book.family != saved.family {
                        *book = saved;
                        self.dirty = false;
                        self.designer.undo.remove(&book.id);
                        self.seed_rules_rail();
                    } else {
                        // Screens and chapter edits remain local and retain the new revision.
                        book.kernels = saved.kernels;
                        book.revision = saved.revision;
                        book.runtime_status = saved.runtime_status;
                        book.runs = saved.runs;
                    }
                }
                let draft = self.engine_edit();
                draft.saved = Some(spec);
                draft.note = "Engine settings saved.".into();
            }
            Err(error) => self.engine_edit().note = format!("Not written. {error}"),
        }
    }
}
