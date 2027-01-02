//! Which page is open, and how the window gets there.

use super::*;

impl Studio {
    /// The table's toolbar: the ruleset, then the scenario. Player and GM stay on the face toggle.
    pub(super) fn desk_heading(&self) -> String {
        let ruleset = self.desk_ruleset_name();
        let scenario = self.desk_scenario_title();
        match (ruleset, scenario) {
            (Some(ruleset), Some(scenario)) => format!("{ruleset}: {scenario}"),
            (Some(ruleset), None) => ruleset,
            (None, Some(scenario)) => scenario,
            (None, None) => match self.desk_face {
                DeskFace::Player => "Player".into(),
                DeskFace::Gm => "GM".into(),
            },
        }
    }

    pub(super) fn desk_scenario_title(&self) -> Option<String> {
        let live = self
            .table_state
            .as_ref()
            .and_then(|state| json_text(state, "scenario"));
        if live.is_some() {
            return live;
        }
        let id = self.table.scenario.as_deref()?;
        self.scenarios
            .iter()
            .find(|scene| scene.id == id)
            .map(|scene| scene.title.clone())
            .filter(|title| !title.is_empty())
    }

    pub(super) fn desk_ruleset_name(&self) -> Option<String> {
        if let Some(name) = self
            .table_state
            .as_ref()
            .and_then(|state| state.get("system"))
            .and_then(|system| json_text(system, "name"))
        {
            return Some(name);
        }
        let id = self
            .table_state
            .as_ref()
            .and_then(|state| json_text(state, "ruleset"))
            .or_else(|| {
                let id = self.table.scenario.as_deref()?;
                self.scenarios
                    .iter()
                    .find(|scene| scene.id == id)
                    .map(|scene| scene.ruleset.clone())
                    .filter(|ruleset| !ruleset.is_empty())
            })?;
        self.books
            .iter()
            .find(|book| book.id == id)
            .map(|book| book.name.clone())
            .filter(|name| !name.is_empty())
            .or_else(|| Some(self.family_name(&id)))
    }

    /// Drop pending campaign confirm when leaving a page. Flash toasts keep fading on their own.
    pub(crate) fn enter_surface(&mut self, next: Surface) {
        self.new_scenario = None;
        self.ask_replay = false;
        if self.surface != next {
            crate::chargen::leave(self);
            // A running scenario takes the window: app navigation folds away and
            // the table panel runs narrower so the story keeps its reading width.
            if next == Surface::Desk {
                self.inspector_before_desk = Some(self.inspector.width());
                self.inspector
                    .set_width(self.inspector.width().min(DESK_PANEL_W));
                self.nav_before_desk = Some(self.sidebar.is_open());
                self.sidebar.set_open(false);
            } else if self.surface == Surface::Desk {
                if let Some(width) = self.inspector_before_desk.take() {
                    self.inspector.set_width(width);
                }
                if let Some(open) = self.nav_before_desk.take() {
                    self.sidebar.set_open(open);
                }
            }
            if self.surface == Surface::Board && !self.shows_board_inspector() {
                self.apply_stats_inspector_chrome(Section::Locations);
                self.section = Section::Locations;
            }
            if self.confirm_new_for.is_some() {
                self.confirm_new_for = None;
                if crate::shell::is_campaign_confirm(&self.status) {
                    self.status.clear();
                }
            }
            if crate::shell::is_flash_status(&self.status) {
                self.status.clear();
            }
        }
        self.surface = next;
        if matches!(
            next,
            Surface::Library | Surface::Rules | Surface::Custom | Surface::Exchange
        ) {
            self.refresh_store(false);
        }
    }

    /// Remember which page raised the current status so other pages do not inherit it.
    pub fn note_status_page(&mut self) {
        if self.status != self.status_seen {
            self.status_seen = self.status.clone();
            self.status_page = self.surface;
        }
    }

    /// Status for the page on screen: a fresh message, or one raised on this page.
    pub fn page_status(&self) -> &str {
        if self.status != self.status_seen || self.status_page == self.surface {
            crate::shell::visible_status(self.surface, &self.status)
        } else {
            ""
        }
    }

    /// Show a top-center pill that fades away. Does not stick in page status.
    pub fn show_flash(&mut self, text: impl Into<String>) {
        let text = text.into();
        if text.trim().is_empty() {
            return;
        }
        self.flash_seq = self.flash_seq.wrapping_add(1);
        self.flash = Some(FlashNotice {
            text,
            at: web_time::Instant::now(),
            seq: self.flash_seq,
        });
    }

    /// Lift one-shot status into the flash pill so shelves and the toolbar stay clean.
    pub fn promote_flash_status(&mut self) -> bool {
        if !crate::shell::is_flash_status(&self.status) {
            return false;
        }
        let text = std::mem::take(&mut self.status);
        self.show_flash(text);
        true
    }

    /// Advance flash fade; clear when finished. Returns true while a pill is alive.
    pub fn tick_flash(&mut self) -> bool {
        let Some(flash) = self.flash.as_ref() else {
            return false;
        };
        if crate::shell::flash_opacity(flash.at) <= 0.0 {
            self.flash = None;
            return false;
        }
        true
    }

    pub fn show_library(&mut self) {
        self.enter_surface(Surface::Library);
        self.shop_pick = None;
        if self.scenario.is_none() {
            self.scenario = self
                .scenarios
                .iter()
                .find(|scene| self.in_shop_scenario(scene))
                .map(|scene| scene.id.clone());
        }
        self.selection = match self.scenario.clone() {
            Some(id) => Selection::Scenario(id),
            None => Selection::None,
        };
        self.load_fields();
    }

    pub fn show_home(&mut self) {
        self.enter_surface(Surface::Home);
    }

    pub fn show_play(&mut self) {
        self.enter_surface(Surface::Play);
        if self.table.scenario.is_none() {
            self.table.scenario = self
                .scenario
                .clone()
                .or_else(|| self.scenarios.first().map(|scene| scene.id.clone()));
        }
        if self.scenario.is_none() {
            self.scenario = self.table.scenario.clone();
        }
    }

    /// The Shop's asset shelf.
    pub fn show_exchange(&mut self) {
        self.enter_surface(Surface::Exchange);
    }

    pub fn show_shop(&mut self, section: ShopSection) {
        match section {
            ShopSection::Scenarios => self.show_library(),
            ShopSection::Rules => self.show_rules(),
            ShopSection::Assets => self.show_exchange(),
        }
        self.shop_pick = None;
    }

    pub fn pick_shop(&mut self, id: &str) {
        self.shop_pick = Some(id.to_string());
    }

    pub fn show_news(&mut self) {
        self.enter_surface(Surface::News);
        self.refresh_news(false);
    }

    pub fn show_custom(&mut self) {
        self.enter_surface(Surface::Custom);
        if self.scenario.is_none() {
            self.scenario = self.scenarios.first().map(|scene| scene.id.clone());
        }
    }

    pub fn show_assets(&mut self, mine: bool, kind: AssetKind) {
        self.enter_surface(Surface::Assets);
        self.assets_mine = mine;
        self.asset = kind;
    }

    pub fn show_my_rules(&mut self) {
        if !self.keep_rules_draft() {
            return;
        }
        self.new_ruleset = false;
        self.enter_surface(Surface::Rules);
        self.rules_mine = true;
        self.book = None;
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = false;
        self.design_pick = None;
        self.selection = Selection::None;
        self.load_fields();
    }

    /// The ruleset-nav row on screen: the one open on a ruleset, or the one waiting
    /// for you to pick a ruleset. The written book is none of these rows.
    pub fn design_tool(&self) -> Option<DesignTool> {
        if self.surface != Surface::Rules || !self.rules_mine {
            return None;
        }
        if self.book.is_none() {
            return self.design_pick;
        }
        if self.screens {
            if self
                .drafts
                .get("@screens.settings_tab")
                .is_some_and(|edit| edit.text == "Characters")
            {
                return Some(DesignTool::Characters);
            }
            return Some(DesignTool::Table);
        }
        if self.kit {
            return Some(DesignTool::Kit);
        }
        if self.engine {
            let pane = self
                .drafts
                .get("@engine.pane")
                .map(|edit| edit.text.as_str())
                .unwrap_or("");
            if pane == "values" {
                return Some(DesignTool::Values);
            }
            if self.rules_focus() == "try" {
                return Some(DesignTool::TryIt);
            }
            return Some(DesignTool::Engine);
        }
        if self.world {
            return Some(DesignTool::World);
        }
        if self.overview {
            return Some(DesignTool::Overview);
        }
        match self.rules_focus() {
            "scenario" => Some(DesignTool::Scenario),
            "review" => Some(DesignTool::Review),
            "gm" => Some(DesignTool::GmDesk),
            "book" => Some(DesignTool::Book),
            _ => None,
        }
    }

    pub(super) fn rules_focus(&self) -> &str {
        self.drafts
            .get("@rules.focus")
            .map(|edit| edit.text.as_str())
            .unwrap_or("")
    }

    /// Drop the map and any nav focus so a tool or the book can take the page.
    pub(super) fn rest_rules_nav(&mut self) {
        self.overview = false;
        if let Some(edit) = self.drafts.get_mut("@rules.focus") {
            edit.text.clear();
        }
    }

    /// The shelf's New ruleset button. The question sits over the shelf.
    pub fn ask_new_ruleset(&mut self) {
        self.show_my_rules();
        if self.book.is_none() {
            self.archived_view = false;
            self.status.clear();
            self.new_ruleset = true;
        }
    }

    /// The question is open, and the shelf it belongs to is still on screen.
    pub fn asks_new_ruleset(&self) -> bool {
        self.new_ruleset && self.surface == Surface::Rules && self.rules_mine && self.book.is_none()
    }

    /// The shelf → a ruleset. It opens on its overview, or on the page the shelf was asked for.
    pub fn open_ruleset(&mut self, id: &str) {
        let asked = self.design_pick.is_some();
        self.open_rules_book(id);
        if !asked && self.book.as_deref() == Some(id) {
            self.show_design(DesignTool::Overview);
        }
    }

    /// Sidebar → a ruleset-nav row. Keeps the ruleset that is open; otherwise the shelf asks which.
    pub fn show_design(&mut self, tool: DesignTool) {
        if self.book.is_none() {
            if !self.keep_rules_draft() {
                return;
            }
            self.enter_surface(Surface::Rules);
            self.rules_mine = true;
            self.archived_view = false;
            self.screens = false;
            self.engine = false;
            self.world = false;
            self.kit = false;
            self.overview = false;
            self.design_pick = Some(tool);
            self.selection = Selection::None;
            self.load_fields();
            return;
        }
        self.design_pick = None;
        self.rules_mine = true;
        self.open_design_tool(tool);
    }

    /// How many records a design page holds, read from the open ruleset. The sidebar
    /// shows it beside the page name.
    /// Procedures, typed settings, sheets, objects, and places. Overview and the rail share this.
    pub fn rules_index(&self) -> Option<RulesIndex> {
        let book = self.open_book_doc()?;
        Some(RulesIndex {
            procedures: {
                let mut ids = std::collections::BTreeSet::new();
                let take = |ids: &mut std::collections::BTreeSet<String>,
                            rows: &[serde_json::Value]| {
                    for row in rows {
                        if let Some(id) = row
                            .get("id")
                            .and_then(|value| value.as_str())
                            .filter(|id| !id.is_empty())
                        {
                            ids.insert(id.to_string());
                        }
                    }
                };
                if let Some(rows) = book
                    .mechanics
                    .get("procedures")
                    .and_then(|doc| doc.get("procedures"))
                    .and_then(|value| value.as_array())
                {
                    take(&mut ids, rows);
                }
                ids.len()
            },
            values: book
                .mechanics
                .iter()
                .filter(|(key, value)| key.as_str() != "procedures" && typed_setting(value))
                .count(),
            characters: book.characters.len()
                + book
                    .character_library
                    .get("shipped")
                    .and_then(|value| value.as_array())
                    .map_or(0, Vec::len),
            objects: ["items", "npcs", "enemies", "puzzles", "tokens"]
                .iter()
                .map(|kind| book.kit.table(kind).len())
                .sum(),
            world: book.world.as_object().map_or(0, |map| map.len()),
            book: book
                .chapters
                .iter()
                .map(|chapter| chapter.entries.len())
                .sum(),
        })
    }

    pub fn design_count(&self, tool: DesignTool) -> Option<usize> {
        if let crate::compiler_status::CompilerView::Ready {
            procedures, values, ..
        } = crate::compiler_status::view(self)
        {
            let compiled = match tool {
                DesignTool::Engine | DesignTool::TryIt => Some(procedures),
                DesignTool::Values => Some(values),
                _ => None,
            };
            if let Some(count) = compiled {
                return (count > 0).then_some(count);
            }
        }
        let index = self.rules_index()?;
        let count = match tool {
            DesignTool::Engine | DesignTool::TryIt => index.procedures,
            DesignTool::Values => index.values,
            DesignTool::Characters => index.characters,
            DesignTool::Kit => index.objects,
            DesignTool::World => index.world,
            DesignTool::Book => index.book,
            _ => 0,
        };
        (count > 0).then_some(count)
    }

    /// The toolbar trail on a ruleset page: the ruleset, then where in it.
    pub fn ruleset_crumb(&self) -> Option<(String, String)> {
        let tool = self.design_tool()?;
        let book = self.open_book_doc()?;
        Some((book.name.clone(), tool.label().to_string()))
    }

    pub(crate) fn open_design_tool(&mut self, tool: DesignTool) {
        match tool {
            DesignTool::Table => self.show_table_designer(),
            DesignTool::Kit => self.show_kit(),
            DesignTool::Engine => self.show_engine_procedures(),
            DesignTool::World => self.show_world(),
            DesignTool::Overview => self.show_overview(),
            DesignTool::Values => self.show_engine_values(),
            DesignTool::Characters => self.show_characters(),
            DesignTool::Book => self.show_book_nav(),
            DesignTool::Scenario => self.show_ruleset_scenario(),
            DesignTool::TryIt => self.show_try_it(),
            DesignTool::Review => self.show_rules_review(),
            DesignTool::GmDesk => self.show_gm_desk(),
        }
    }

    pub fn show_overview(&mut self) {
        self.enter_surface(Surface::Rules);
        self.rest_rules_nav();
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = true;
        self.selection = Selection::None;
        if let Some(name) = self.open_book_doc().map(|book| book.name.clone()) {
            self.draft_mut("overview-ruleset-name").text = name;
        }
    }

    pub fn show_engine_procedures(&mut self) {
        self.show_engine();
        self.draft_mut("@engine.pane").text = "procedures".into();
        self.draft_mut("@engine.group").text.clear();
        self.draft_mut("@engine.proc").text.clear();
        self.draft_mut("@rules.focus").text.clear();
    }

    pub fn show_engine_values(&mut self) {
        self.show_engine();
        self.draft_mut("@engine.pane").text = "values".into();
        self.draft_mut("@rules.focus").text.clear();
        self.seed_ruling_drafts();
    }

    pub fn show_characters(&mut self) {
        self.show_screens();
        self.draft_mut("@screens.settings_tab").text = "Characters".into();
    }

    pub fn show_table_designer(&mut self) {
        self.show_screens();
        if self
            .drafts
            .get("@screens.settings_tab")
            .is_some_and(|edit| edit.text == "Characters")
        {
            self.draft_mut("@screens.settings_tab").text = "Cover".into();
        }
    }

    /// The written book: chapters, rules, and the other authoring sub-pages.
    pub fn show_book_nav(&mut self) {
        self.enter_surface(Surface::Rules);
        let chapter = if self
            .open_book_doc()
            .is_some_and(|book| book.chapters.iter().any(|c| c.id == self.chapter))
        {
            self.chapter.clone()
        } else {
            self.open_book_doc()
                .and_then(|book| book.chapters.first().map(|c| c.id.clone()))
                .unwrap_or_default()
        };
        self.open_chapter(&chapter);
        if self.compiles_from_rules() {
            self.seed_book_notes();
        }
    }

    /// GM Desk. A running table opens the live face. Otherwise the ruleset's scenes
    /// stay on the authoring page until a table is started.
    pub fn show_gm_desk(&mut self) {
        if self.desk.is_some() {
            self.show_desk(DeskFace::Gm);
            return;
        }
        self.enter_surface(Surface::Rules);
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = false;
        self.rest_rules_nav();
        self.draft_mut("@rules.focus").text = "gm".into();
        self.selection = Selection::None;
    }

    pub fn show_ruleset_scenario(&mut self) {
        self.enter_surface(Surface::Rules);
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = false;
        self.selection = Selection::None;
        self.draft_mut("@rules.focus").text = "scenario".into();
    }

    pub fn show_try_it(&mut self) {
        let selected = self
            .drafts
            .get("@engine.proc")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let id = self.open_book_doc().and_then(|book| {
            let rows = book
                .mechanics
                .get("procedures")
                .and_then(|doc| doc.get("procedures"))
                .and_then(|value| value.as_array())?;
            let chosen = if !selected.is_empty()
                && rows.iter().any(|row| {
                    row.get("id").and_then(|value| value.as_str()) == Some(selected.as_str())
                }) {
                selected
            } else {
                rows.first()
                    .and_then(|row| row.get("id"))
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            (!chosen.is_empty()).then_some(chosen)
        });
        self.show_engine_procedures();
        self.draft_mut("@rules.focus").text = "try".into();
        if let Some(id) = id {
            self.draft_mut("@engine.proc").text = id;
            self.draft_mut("@engine.tab").text = "steps".into();
        }
    }

    pub fn show_rules_review(&mut self) {
        self.show_book_nav();
        self.draft_mut("@rules.focus").text = "review".into();
    }

    /// Open one procedure on the Engine page, the way the overview map does.
    pub fn open_named_procedure(&mut self, id: &str) {
        self.show_engine_procedures();
        crate::procedure_ui::open_procedure(self, id);
    }

    /// Back to the ruleset picker for the tool that is open.
    pub fn change_design_ruleset(&mut self) {
        let Some(tool) = self.design_tool() else {
            return;
        };
        if !self.keep_rules_draft() {
            return;
        }
        self.book = None;
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = false;
        self.design_pick = Some(tool);
        self.selection = Selection::None;
        self.load_fields();
    }

    /// Sidebar → Rules. From inside a Design tool this returns to the same ruleset's book;
    /// otherwise it opens the shelf.
    pub fn show_rules_book_or_shelf(&mut self) {
        if self.surface == Surface::Rules
            && self.book.is_some()
            && self
                .design_tool()
                .is_some_and(|tool| tool != DesignTool::Book)
        {
            let chapter = self
                .open_book_doc()
                .and_then(|book| {
                    book.chapters
                        .iter()
                        .find(|c| c.id == self.chapter)
                        .or(book.chapters.first())
                })
                .map(|c| c.id.clone())
                .unwrap_or_default();
            self.open_chapter(&chapter);
            return;
        }
        self.show_my_rules();
    }

    /// Open one of the scenarios on this machine, including ones already written.
    pub fn open_scenario_board(&mut self, id: &str) {
        if !self.scenarios.iter().any(|scene| scene.id == id) {
            self.status = "Scenario not found.".into();
            return;
        }
        if self.dirty && self.scenario.as_deref().is_some_and(|open| open != id) {
            if self.confirm_leave.as_deref() != Some(id) {
                let title = self
                    .open_scenario()
                    .map(|scene| scene.title.clone())
                    .unwrap_or_default();
                self.confirm_leave = Some(id.to_string());
                self.status = format!(
                    "{title} has unsaved changes. Save first, or open it again to discard them."
                );
                return;
            }
            self.discard_open_scenario();
        }
        self.confirm_leave = None;
        self.scenario = Some(id.to_string());
        self.table.scenario = Some(id.to_string());
        self.focus.clear();
        self.open_board();
    }

    /// Unsaved work anywhere: Board or Rules fields, the live editor, or an engine draft.
    pub fn has_unsaved(&self) -> bool {
        self.dirty || self.editor_dirty || self.engine_draft().is_some_and(|draft| draft.dirty())
    }

    /// Throw away unsaved Board edits by reading the open scenario back from disk.
    pub(super) fn discard_open_scenario(&mut self) {
        self.dirty = false;
        let Some(open) = self.open_scenario() else {
            return;
        };
        if open.file.is_empty() || cfg!(test) {
            return;
        }
        let path = crate::hold::scenarios_dir().join(&open.file);
        let Some(mut fresh) = crate::catalog::read_scenario(&path) else {
            return;
        };
        let id = open.id.clone();
        if let Some(scene) = self.scenarios.iter_mut().find(|scene| scene.id == id) {
            fresh.built_in = scene.built_in;
            *scene = fresh;
        }
    }

    pub fn open_board(&mut self) {
        self.focus.clear();
        let Some(id) = self.scenario.clone() else {
            self.status = "Pick a scenario first.".into();
            return;
        };
        let starting = self
            .scenarios
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.starting.clone())
            .unwrap_or_default();
        self.enter_surface(Surface::Board);
        self.apply_stats_inspector_chrome(Section::Locations);
        self.section = Section::Locations;
        self.selection = if starting.is_empty() {
            Selection::None
        } else {
            Selection::Place(starting)
        };
        self.load_fields();
    }

    pub fn set_section(&mut self, index: usize) {
        let next = Section::from_index(index);
        self.apply_stats_inspector_chrome(next);
        self.section = next;
        self.select_first_in_section();
    }

    pub(super) fn apply_stats_inspector_chrome(&mut self, next: Section) {
        // Stats and the adventure's own rules each fill the page.
        let whole = |section| matches!(section, Section::Stats | Section::Rules);
        let was_stats = self.section == Section::Stats;
        let now_stats = next == Section::Stats;
        if was_stats && !now_stats {
            self.stats_jobs.cancel_read();
        }
        if !whole(self.section) && whole(next) {
            self.stats_inspector_was_open = self.inspector.is_open();
            self.inspector.set_open(false);
        } else if whole(self.section) && !whole(next) {
            self.inspector.set_open(self.stats_inspector_was_open);
        }
    }

    /// Board RHSP is hidden for the entire Stats section (dashboard + detail).
    pub fn shows_board_inspector(&self) -> bool {
        !(self.surface == Surface::Board && matches!(self.section, Section::Stats | Section::Rules))
    }

    pub fn select_stats_overview(&mut self) {
        self.apply_stats_inspector_chrome(Section::Stats);
        self.section = Section::Stats;
        self.selection = Selection::StatsOverview;
        crate::stats::refresh_focus(self);
        self.load_fields();
    }

    pub fn focus_stats_campaign(&mut self, id: &str) {
        self.apply_stats_inspector_chrome(Section::Stats);
        self.section = Section::Stats;
        self.selection = Selection::StatsOverview;
        if self.stats_focus_campaign.as_deref() == Some(id) {
            self.stats_focus_campaign = None;
        } else {
            self.stats_focus_campaign = Some(id.to_string());
        }
        crate::stats::refresh_focus(self);
        self.load_fields();
    }

    pub fn clear_stats_focus(&mut self) {
        self.stats_focus_campaign = None;
        self.selection = Selection::StatsOverview;
        crate::stats::refresh_focus(self);
        self.load_fields();
    }

    pub fn select_playthrough(&mut self, id: &str) {
        self.apply_stats_inspector_chrome(Section::Stats);
        self.section = Section::Stats;
        self.selection = Selection::Playthrough(id.to_string());
        self.stats_focus_campaign = Some(id.to_string());
        crate::stats::refresh_dossier(self, id);
        self.load_fields();
    }

    pub fn edit_scenario(&mut self) {
        let Some(id) = self.scenario.clone() else {
            return;
        };
        if self.surface == Surface::Board && !self.shows_board_inspector() {
            self.apply_stats_inspector_chrome(Section::Locations);
            self.section = Section::Locations;
        }
        self.selection = Selection::Scenario(id);
        self.load_fields();
    }

    pub fn show_rules(&mut self) {
        if !self.keep_rules_draft() {
            return;
        }
        self.enter_surface(Surface::Rules);
        self.rules_mine = false;
        self.book = None;
        self.design_pick = None;
        self.shop_pick = None;
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = false;
        self.selection = Selection::None;
        self.load_fields();
    }

    pub fn show_screens(&mut self) {
        self.enter_surface(Surface::Rules);
        self.rest_rules_nav();
        self.screens = true;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.designer.hover = None;
        self.designer.dragging = None;
        self.selection = Selection::None;
        self.load_fields();
    }

    /// Open a bound entry's real editor: Engine values, or a Table settings tab.
    pub fn open_bound_editor(&mut self, destination: &str) {
        match destination {
            "Dice" | "Mechanics" | "Cover" | "Tabs" | "Waiting" | "Characters" => {
                self.show_screens();
                self.drafts
                    .entry("@screens.settings_tab".into())
                    .or_insert_with(|| TextEdit::new(""))
                    .text = destination.to_string();
            }
            _ => self.show_engine(),
        }
    }

    pub fn show_engine(&mut self) {
        self.enter_surface(Surface::Rules);
        self.rest_rules_nav();
        self.screens = false;
        self.engine = true;
        self.world = false;
        self.kit = false;
        self.selection = Selection::None;
        self.load_fields();
        let Some(book) = self.open_book_doc() else {
            return;
        };
        if book.built_in || book.runtime_status == "invalid" || self.engine_draft().is_some() {
            return;
        }
        let Some(spec) = book
            .kernels
            .as_ref()
            .and_then(|wire| serde_json::from_value::<EngineSpec>(wire.clone()).ok())
            .filter(|spec| spec.supported(&self.kernel_catalog))
        else {
            return;
        };
        self.engine_drafts
            .insert(book.id.clone(), EngineDraft::new(spec, true));
    }

    pub fn show_world(&mut self) {
        self.enter_surface(Surface::Rules);
        self.rest_rules_nav();
        self.screens = false;
        self.engine = false;
        self.world = true;
        self.kit = false;
        self.selection = Selection::None;
        let world_drafts: Vec<(String, String)> = self
            .drafts
            .iter()
            .filter(|(key, _)| key.starts_with("@world."))
            .map(|(key, edit)| (key.clone(), edit.text.clone()))
            .collect();
        self.load_fields();
        for (key, value) in world_drafts {
            self.drafts.insert(key, TextEdit::new(value));
        }
        self.world_enter();
    }
}
