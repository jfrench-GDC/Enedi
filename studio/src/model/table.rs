//! The live table: starting it, joining it, and the desk that shows it.

use super::*;

impl Studio {
    pub fn set_company(&mut self, company: Company) {
        self.table.company = Some(company);
        if company == Company::Solo {
            self.table.guide = Guide::Ai;
        }
        self.enter_surface(Surface::Play);
        self.status.clear();
    }

    pub fn set_guide(&mut self, guide: Guide) {
        if self.table.company == Some(Company::Solo) && guide == Guide::Human {
            self.table.guide = Guide::Ai;
            self.status = "Solo play is with the AI GM.".into();
            return;
        }
        self.table.guide = guide;
        self.status.clear();
    }

    pub fn pick_table_scenario(&mut self, id: &str) {
        self.table.scenario = Some(id.to_string());
        self.scenario = Some(id.to_string());
    }

    pub fn set_table(&mut self) -> bool {
        if self.table.company.is_none() {
            self.status = "Choose solo or a group.".into();
            return false;
        }
        let Some(id) = self.table.scenario.clone() else {
            self.status = "Pick a scenario for the table.".into();
            return false;
        };
        let title = self
            .scenarios
            .iter()
            .find(|scene| scene.id == id)
            .map(|scene| scene.title.clone())
            .unwrap_or(id);
        let company = match self.table.company {
            Some(Company::Solo) => "Solo",
            Some(Company::Group) => "A group",
            None => "No table",
        };
        let guide = match self.table.guide {
            Guide::Ai => "AI GM",
            Guide::Human => "human GM",
        };
        self.status = format!("{title}. {company}, {guide}.");
        true
    }

    /// Record the table, start its engine, and open the desk that already runs this ruleset.
    pub fn play_table(&mut self) {
        self.confirm_new_for = None;
        self.open_table(false);
    }

    /// Play on the board: save, then sit down at this scenario. A game already under way on it
    /// was made from the older file, so ask which one is meant.
    pub fn play_board(&mut self) {
        let Some(id) = self.scenario.clone() else {
            return;
        };
        if self.dirty {
            self.save();
            if self.dirty {
                return;
            }
        }
        self.table.scenario = Some(id.clone());
        if self.has_saved_game(&id) {
            self.ask_replay = true;
        } else {
            self.open_table(false);
        }
    }

    pub fn replay_board(&mut self, fresh: bool) {
        self.ask_replay = false;
        self.open_table(fresh);
    }

    fn has_saved_game(&self, id: &str) -> bool {
        if self
            .desk
            .as_ref()
            .is_some_and(|desk| desk.scenario_id == id)
        {
            return true;
        }
        // A page cannot see the host's saves, so it asks.
        #[cfg(target_arch = "wasm32")]
        return true;
        #[cfg(not(target_arch = "wasm32"))]
        return !cfg!(test)
            && enedi_core::campaign_backup::has_campaign(&crate::table::campaign_database(), id);
    }

    pub fn new_campaign(&mut self) {
        let Some(id) = self.table.scenario.clone() else {
            self.status = "Pick a scenario for the table.".into();
            return;
        };
        if self.confirm_new_for.as_ref() != Some(&id) {
            self.confirm_new_for = Some(id);
            // The host of a page keeps the old one itself.
            self.status = if cfg!(target_arch = "wasm32") {
                "Start a new campaign? Your existing campaign stays saved."
            } else {
                "Start a new campaign? The one you have is backed up first."
            }
            .into();
            return;
        }
        self.confirm_new_for = None;
        self.open_table(true);
    }

    pub(super) fn open_table(&mut self, fresh: bool) {
        self.keep_account();
        if !self.set_table() {
            return;
        }
        let Some(id) = self.table.scenario.clone() else {
            return;
        };
        let Some(scene) = self.scenarios.iter().find(|scene| scene.id == id) else {
            self.status = "Pick a scenario for the table.".into();
            return;
        };
        let file = scene.file.clone();
        let title = scene.title.clone();
        if file.is_empty() {
            self.status = format!("{title} has no scenario file.");
            return;
        }
        let guide = self.table.guide;
        #[cfg(test)]
        {
            let _ = (guide, file, fresh);
            return;
        }
        #[cfg(not(test))]
        {
            if crate::table::launching() {
                self.status = "The table is still starting.".into();
                return;
            }
            if crate::table::busy() {
                self.status =
                    "Wait for the current table action before switching campaigns.".into();
                return;
            }
            if self.editor_dirty {
                self.status =
                    "Save or discard the live editor draft before switching campaigns.".into();
                return;
            }
            let face = if guide == Guide::Human {
                DeskFace::Gm
            } else {
                DeskFace::Player
            };
            // The page's own table is the only one a browser can sit at; the host
            // starts tables, and this one switches scenario in place. Shared-token
            // party tables refuse /api/launch without the GM cookie, so Play hands
            // the pick to /gm and finishes after the desk page loads.
            #[cfg(target_arch = "wasm32")]
            {
                let desk = self.desk.get_or_insert_with(crate::table::page);
                if fresh || desk.scenario_id != id {
                    match desk.switch(&file, &id, fresh) {
                        Ok(()) => {}
                        Err(err) if crate::net::needs_gm_desk(&err) => {
                            if let Err(store_err) =
                                crate::net::stash_pending_switch(&file, &id, fresh)
                            {
                                self.status = store_err;
                                return;
                            }
                            self.status = "Opening the GM desk to change this party table…".into();
                            if let Err(nav_err) = crate::net::go_to("/gm") {
                                self.status = nav_err;
                            }
                            return;
                        }
                        Err(err) => {
                            self.status = err;
                            return;
                        }
                    }
                }
                self.seat_desk(face, &title);
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let mut launch = self.account.launch();
                launch.manual = guide == Guide::Human;
                launch.lan = self.table.company == Some(Company::Group);
                let reuse = self.desk.as_ref().is_some_and(|desk| desk.uses(&launch));
                if reuse
                    && !fresh
                    && self
                        .desk
                        .as_ref()
                        .is_some_and(|desk| desk.scenario_id == id)
                {
                    self.desk_face = face;
                    self.reveal_desk();
                    return;
                }
                if reuse && self.desk.as_ref().is_some_and(|desk| desk.is_native()) {
                    self.desk = None;
                    crate::table::start_in_background(&file, &id, &launch, fresh);
                    self.starting_table = Some((face, title.clone()));
                    self.status = format!("Starting {title}…");
                    return;
                }
                if reuse {
                    if let Err(err) = self.desk.as_mut().unwrap().switch(&file, &id, fresh) {
                        self.status = err;
                        return;
                    }
                } else {
                    self.desk = None;
                    crate::table::start_in_background(&file, &id, &launch, fresh);
                    self.starting_table = Some((face, title.clone()));
                    self.status = format!("Starting {title}…");
                    return;
                }
                self.seat_desk(face, &title);
            }
        }
    }

    /// Collect a table server started in the background and open its desk.
    pub fn take_started_table(&mut self) -> bool {
        let Some(result) = crate::table::take_started() else {
            return false;
        };
        let Some((face, title)) = self.starting_table.take() else {
            return true;
        };
        match result {
            Ok(desk) => {
                self.desk = Some(desk);
                self.seat_desk(face, &title);
            }
            Err(err) => {
                let lower = err.to_ascii_lowercase();
                let hint = if lower.contains("provider")
                    || lower.contains("ollama")
                    || lower.contains("model")
                {
                    " The GM's model isn't reachable. Start it, or choose Offline in Account to play now."
                } else {
                    ""
                };
                self.status = format!("{title} did not start: {err}{hint}");
            }
        }
        true
    }

    #[cfg_attr(test, allow(dead_code))]
    pub(crate) fn seat_desk(&mut self, face: DeskFace, title: &str) {
        self.desk_face = face;
        self.desk_ability = None;
        self.desk_theater_seen = [None, None];
        self.desk_reaction = None;
        self.desk_terminal_dismissed = false;
        self.desk_reset_confirm = false;
        self.table_state = None;
        self.hand = crate::handover::Hand::left();
        self.desk_at = None;
        self.forge_seeded = false;
        self.forge_hp = 15;
        self.forge_sanity = 10;
        self.forge_slots.clear();
        self.ensure_forge_slots();
        self.dice_mark.clear();
        self.dice_until = None;
        self.theater_dice_until = None;
        self.dice_tumble_at = None;
        self.theater_dice_mark = None;
        self.clear_dice_sfx();
        crate::table::clear_seat();
        self.enter_surface(Surface::Desk);
        self.status = format!("{title} is on the table.");
        self.refresh_desk();
    }

    /// Notice a table server that exited on its own, and say how to bring it back.
    pub fn check_host(&mut self) -> bool {
        let Some(reason) = self.desk.as_mut().and_then(|desk| desk.stopped()) else {
            return false;
        };
        self.desk = None;
        self.table_state = None;
        if self.surface == Surface::Desk {
            self.enter_surface(Surface::Play);
        }
        self.status = format!("The table stopped: {reason}. Press Play to start it again.");
        true
    }

    pub fn reveal_desk(&mut self) {
        if self.desk.is_none() {
            self.status = "Play a scenario to open the desk.".into();
            return;
        }
        self.enter_surface(Surface::Desk);
        self.refresh_desk();
    }

    pub fn join_desk(&mut self) {
        // Another table is another page in the browser.
        #[cfg(target_arch = "wasm32")]
        {
            let invite = self.desk_invite.text.trim().to_string();
            if !invite.starts_with("http://") && !invite.starts_with("https://") {
                self.status = "Paste the invite link the host shared.".into();
                return;
            }
            if let Err(error) = crate::net::go_to(&invite) {
                self.status = error;
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.join_local_desk();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn join_local_desk(&mut self) {
        if self.desk.is_some() {
            self.status = "Disconnect from the current table before joining another.".into();
            return;
        }
        if crate::table::busy() {
            self.status = "Wait for the current table request to finish.".into();
            return;
        }
        match crate::table::join_local(&self.desk_invite.text) {
            Ok(desk) => {
                crate::table::clear_seat();
                self.desk = Some(desk);
                self.table_state = None;
                self.desk_invite = TextEdit::new("");
                self.desk_tab.clear();
                self.desk_theater_seen = [None, None];
                self.desk_at = None;
                self.status = "Connected as a guest.".into();
                self.show_desk(DeskFace::Player);
            }
            Err(error) => self.status = error,
        }
    }

    pub fn disconnect_guest(&mut self) {
        if crate::table::busy() || !self.desk.as_ref().is_some_and(|desk| desk.is_guest()) {
            return;
        }
        self.desk = None;
        self.table_state = None;
        self.desk_line = TextEdit::new("");
        crate::table::clear_seat();
        self.enter_surface(Surface::Library);
        self.status = "Disconnected from the table.".into();
    }

    pub fn open_player_desk(&mut self) {
        if self.desk.is_none() {
            self.play_table();
        }
        self.show_desk(DeskFace::Player);
    }

    pub fn open_gm_desk(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            if self.desk.as_ref().is_some_and(|desk| desk.is_guest()) {
                self.status = "Only the host can open the GM desk.".into();
                return;
            }
            // The GM cookie is set by the /gm page, not by flipping the desk face.
            if !self.desk.as_ref().is_some_and(|desk| desk.is_gm_page()) {
                if let Err(err) = crate::net::go_to("/gm") {
                    self.status = err;
                }
                return;
            }
        }
        if self.desk.is_none() {
            self.play_table();
        }
        self.show_desk(DeskFace::Gm);
    }

    /// Solo play with the AI GM keeps the GM screen out of reach so the scenario stays unspoiled.
    pub fn gm_screen_hidden(&self) -> bool {
        if self.desk.as_ref().is_some_and(|desk| desk.is_gm_page()) {
            return false;
        }
        self.table.company == Some(Company::Solo) && self.table.guide == Guide::Ai
    }

    pub(crate) fn show_desk(&mut self, face: DeskFace) {
        if face == DeskFace::Gm && self.desk.as_ref().is_some_and(|desk| desk.is_guest()) {
            self.status = "Only the host can open the GM desk.".into();
            return;
        }
        if face == DeskFace::Gm && self.gm_screen_hidden() {
            self.status =
                "Solo play hides the GM screen. Choose Group on the Play page to open it.".into();
            return;
        }
        if self.desk_face != face {
            if self.desk_recording.is_some() {
                self.cancel_recording();
            }
            self.desk_tab.clear();
        }
        self.desk_face = face;
        if self.desk.is_none() {
            return;
        }
        self.enter_surface(Surface::Desk);
        self.fit_gm_workspace(face == DeskFace::Gm);
        self.desk_at = None;
        self.refresh_desk();
    }

    /// The GM workspace narrows the inspector so the world browser and stage get the room.
    pub fn fit_gm_workspace(&mut self, gm: bool) {
        if gm {
            self.inspector.set_open(true);
            self.inspector
                .set_width(self.inspector.width().min(GM_PANEL_W));
        } else {
            self.inspector
                .set_width(DESK_PANEL_W.min(self.inspector_before_desk.unwrap_or(DESK_PANEL_W)));
        }
    }

    pub fn set_desk_tab(&mut self, id: &str) {
        self.desk_tab = id.to_string();
        self.rail_pulse.insert(id.to_string(), 0);
        if let Some(state) = self.table_state.clone() {
            let attn = crate::desk::rail_attention(id, &state);
            self.rail_ack.insert(id.to_string(), attn);
        }
    }

    pub fn set_desk_journal(&mut self, id: &str) {
        self.desk_journal = id.to_string();
    }

    pub fn set_desk_story(&mut self, mode: &str) {
        if mode == "log" || mode == "narrative" {
            self.desk_story = mode.to_string();
        }
    }

    pub fn journal_open(&self, id: &str) -> bool {
        self.desk_open.iter().any(|row| row == id)
    }

    pub fn open_journal_entry(&mut self, page: &str, id: &str) {
        self.desk_tab = "journal".into();
        self.desk_journal = page.to_string();
        if !self.journal_open(id) {
            self.desk_open.push(id.to_string());
        }
    }

    pub fn toggle_journal_row(&mut self, id: &str) {
        if let Some(index) = self.desk_open.iter().position(|row| row == id) {
            self.desk_open.remove(index);
            return;
        }
        self.desk_open.push(id.to_string());
    }

    pub fn open_scenario_builder(&mut self) {
        if self.editor_dirty {
            self.editor_status =
                "Save your in-play changes before opening the Scenario Builder.".into();
            return;
        }
        if let Some(id) = self
            .desk
            .as_ref()
            .map(|desk| desk.scenario_id.clone())
            .filter(|id| !id.is_empty())
        {
            self.scenario = Some(id);
        }
        self.editor_open = false;
        self.open_board();
    }

    pub fn refresh_desk(&mut self) -> bool {
        let Some(desk) = self.desk.as_ref() else {
            return false;
        };
        let port = desk.port;
        let token = desk.token().to_string();
        crate::table::kick(port, &token, self.desk_face == DeskFace::Gm, None, false)
    }

    pub fn desk_act(&mut self, path: &str, body: serde_json::Value) {
        let Some(desk) = self.desk.as_ref() else {
            return;
        };
        // Typed words can lead to a roll the player did not ask for. That one, and a
        // roll already waiting before this press, stay with the Continue button.
        let throws = self.desk_face == DeskFace::Player
            && path != "/api/turn"
            && path != "/api/seats/claim"
            && body["type"] != "continue_roll"
            && !self.roll_waits();
        let body = crate::commands::stamp(path, &body);
        crate::table::kick(
            desk.port,
            desk.token(),
            self.desk_face == DeskFace::Gm,
            Some((path.to_string(), body)),
            throws,
        );
    }

    /// A roll waits for this seat to throw it.
    pub(super) fn roll_waits(&self) -> bool {
        self.table_state
            .as_ref()
            .is_some_and(|state| state["roll_continue"] == true)
    }

    pub fn set_vital_hp(&mut self, hp: f32) {
        let budget = self
            .table_state
            .as_ref()
            .and_then(|state| state.get("pc"))
            .and_then(|pc| pc.get("vitals_budget"))
            .and_then(|value| value.as_i64())
            .unwrap_or(25) as i32;
        let budget = budget.max(2);
        let hp = (hp.round() as i32).clamp(1, budget - 1);
        self.forge_hp = hp;
        self.forge_sanity = budget - hp;
    }

    pub fn set_vital_sanity(&mut self, sanity: f32) {
        let budget = self
            .table_state
            .as_ref()
            .and_then(|state| state.get("pc"))
            .and_then(|pc| pc.get("vitals_budget"))
            .and_then(|value| value.as_i64())
            .unwrap_or(25) as i32;
        let budget = budget.max(2);
        let sanity = (sanity.round() as i32).clamp(1, budget - 1);
        self.forge_sanity = sanity;
        self.forge_hp = budget - sanity;
    }

    pub fn say_line(&mut self) {
        let text = self.desk_line.text.trim().to_string();
        if text.is_empty() {
            return;
        }
        // Sent with Return, the box keeps the cursor for the next line.
        let focused = self.desk_line.focused;
        self.desk_line = TextEdit::new("");
        self.desk_line.focused = focused;
        // The spoken words went with the line, so the dictation must not write them again.
        if self.desk_live.as_ref().is_some_and(|live| live.any()) {
            self.cancel_recording();
        }
        let mut body = serde_json::json!({ "text": text });
        if self.desk_face == DeskFace::Gm {
            body["as"] = "gm".into();
        }
        self.desk_act("/api/turn", body);
    }

    pub fn stop_turn(&mut self) {
        if let Some(desk) = self.desk.as_ref() {
            crate::table::stop_turn(desk.port, desk.token(), self.desk_face == DeskFace::Gm);
        }
    }

    pub fn reset_desk_campaign(&mut self) {
        if self.desk_reset_confirm {
            self.desk_reset_confirm = false;
            self.desk_act("/api/reset", serde_json::json!({}));
        } else {
            self.desk_reset_confirm = true;
        }
    }

    pub fn take_desk_note(&mut self) -> bool {
        let notes = crate::table::take_notes();
        let any = !notes.is_empty();
        for note in notes {
            let shown = note
                .state
                .filter(|state| crate::handover::shows(self, state));
            if let Some(state) = shown {
                if self
                    .table_state
                    .as_ref()
                    .and_then(|old| old.pointer("/pc/pending_attack"))
                    != state.pointer("/pc/pending_attack")
                    || self
                        .table_state
                        .as_ref()
                        .and_then(|old| old.pointer("/last_incoming/event_id"))
                        != state.pointer("/last_incoming/event_id")
                {
                    self.desk_reaction = None;
                }
                if self
                    .table_state
                    .as_ref()
                    .and_then(|old| old.get("campaign_id"))
                    != state.get("campaign_id")
                {
                    self.desk_terminal_dismissed = false;
                    self.desk_reset_confirm = false;
                    self.desk_theater_seen = [None, None];
                    self.theater_dice_mark = None;
                    self.theater_dice_until = None;
                    self.desk_ability = None;
                    self.forge_seeded = false;
                    self.rail_pulse.clear();
                    self.rail_ack.clear();
                    self.rail_snap = None;
                }
                let mark = dice_mark_of(&state);
                if !mark.is_empty() && mark != self.dice_mark {
                    let already_tumbling = self
                        .dice_until
                        .is_some_and(|until| web_time::Instant::now() < until);
                    self.dice_mark = mark;
                    // Roll button starts the tumble immediately; a late
                    // reply only refreshes faces unless nothing is spinning.
                    if !already_tumbling {
                        self.start_dice_tumble();
                    }
                }
                self.table_state = Some(state);
                crate::desk::sync_rail_notices(self);
                crate::chargen::sync(self);
                self.seed_forge();
                if crate::desk::creating(self) {
                    self.inspector.set_open(true);
                }
                self.sync_scene_audio();
            }
            if let Some(world) = note.gm {
                if self
                    .gm_world
                    .as_ref()
                    .and_then(|old| old.get("campaign_id"))
                    != world.get("campaign_id")
                {
                    self.gm.pick = None;
                    self.gm.note = None;
                    self.gm.battle_at.clear();
                    self.gm.battle_token = None;
                }
                self.gm_world = Some(world);
            }
            if let Some(message) = note.message.filter(|_| self.desk_face == DeskFace::Gm) {
                self.show_flash(message);
            }
            if let Some(err) = note.error {
                if note.acted {
                    let dropped = err.contains("did not answer") || err.contains("stopped");
                    crate::commands::settle_last(!dropped);
                }
                self.status = err;
                if let Some(line) = note.unsaid {
                    // Anything typed meanwhile stays.
                    if self.desk_line.text.trim().is_empty() {
                        self.desk_line = TextEdit::new(&line);
                    }
                }
            } else if note.acted {
                crate::commands::settle_last(true);
            }
        }
        any
    }
}
